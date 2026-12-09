// Runs Stremio's server.js with a few changes to its torrent engine, made in
// memory when it loads: the downloaded server.js stays byte for byte the
// official one (its SHA-256 is checked when the app is packaged).
//
//   node server-tuning.js            runs ./server.js (next to this file)
//   STREMIO_SERVER_JS=/path/server.js node server-tuning.js
//   require('./server-tuning.js').run('/path/server.js')   (Android bootstrap)
//
// Each change looks for one exact piece of the official code. When a new
// server version changes that piece, the change is left out (and logged) and
// the server runs as it is: never worse than without this file.
//
// The same file is in stremio-mobile (android/app/src/streaming-server).
'use strict';

const fs = require('fs');
const path = require('path');
const Module = require('module');

// Below this much video already downloaded ahead of what the player reads, the
// torrent profile's speed limits are lifted: the limits are there to leave
// bandwidth for other things, not to starve the film. 256 MiB is ~30 s of a
// 4K remux (70 Mbit/s) or ~2 min of a 4K WEB-DL.
const STARVING_AHEAD_BYTES = 256 * 1024 * 1024;

// Helper the patched code calls (one global name, unlikely to clash).
const PRELUDE = `var __stremioTuning = {
    starving: function(engine) {
        var torrent = engine && engine.torrent;
        if (!torrent || !torrent.pieceLength || !Array.isArray(engine.selection)) return false;
        var aheadPieces = Math.ceil(${STARVING_AHEAD_BYTES} / torrent.pieceLength);
        return engine.selection.some(function(sel) {
            if (typeof sel.readAt !== 'number') return false;
            var next = sel.from + sel.offset;
            return next <= sel.to && next - sel.readAt < aheadPieces;
        });
    }
};
`;

const PATCHES = [
    {
        // Each file stream remembers the piece the player reads now.
        name: 'read position',
        find: 'if (debug("read piece " + this._piece), this._missing) {',
        replace: 'if (debug("read piece " + this._piece), this.selection.readAt = this._piece, this._missing) {',
    },
    {
        // Hard speed limit (the profile's "pulse"): not while the player is
        // short of video.
        name: 'hard limit yields to playback',
        find: 'if (engine.emit("update"), swarm.downloaded >= engine._flood && swarm.downloadSpeed() > engine.pulse) return delayupdatetick();',
        replace: 'if (engine.emit("update"), swarm.downloaded >= engine._flood && swarm.downloadSpeed() > engine.pulse && !__stremioTuning.starving(engine)) return delayupdatetick();',
        needs: 'read position',
    },
    {
        // Soft limit (stop looking for more peers once fast enough): keep
        // looking while the player is short of video.
        name: 'soft limit yields to playback',
        find: 'primaryCond && minPeerCond ? e.swarm.pause() : e.swarm.resume();',
        replace: 'primaryCond && minPeerCond && !__stremioTuning.starving(e) ? e.swarm.pause() : e.swarm.resume();',
        needs: 'read position',
    },
    {
        // On Android the official default is no disk cache: only 15 MB ahead of
        // the player is downloaded, so any dip of a slow connection stops the
        // film. A 1 GiB cache lets it download ahead. (New installs; the
        // Android bootstrap moves existing ones once.)
        name: 'android disk cache',
        find: '"android" === process.platform ? 0 : 2147483648',
        replace: '"android" === process.platform ? 1073741824 : 2147483648',
    },
];

function count(source, text) {
    let n = 0;
    for (let i = source.indexOf(text); i !== -1; i = source.indexOf(text, i + text.length)) n++;
    return n;
}

/** The patched source and the names of the changes applied. */
function patch(source) {
    const applied = new Set();
    for (const p of PATCHES) {
        if (p.needs && !applied.has(p.needs)) {
            console.warn(`[server-tuning] skipped "${p.name}" (needs "${p.needs}")`);
            continue;
        }
        const n = count(source, p.find);
        if (n !== 1) {
            console.warn(`[server-tuning] skipped "${p.name}": found ${n} times`);
            continue;
        }
        source = source.replace(p.find, () => p.replace);
        applied.add(p.name);
    }
    return { source: PRELUDE + source, applied: [...applied] };
}

/** Loads and runs server.js (patched) as if `node server.js` had run it. */
function run(serverPath) {
    serverPath = path.resolve(serverPath);
    const original = fs.readFileSync(serverPath, 'utf8');
    let source = original;
    try {
        const result = patch(original);
        source = result.source;
        console.log(`[server-tuning] ${result.applied.length}/${PATCHES.length}: ${result.applied.join(', ') || 'none'}`);
    } catch (error) {
        console.error('[server-tuning] not applied:', error);
    }
    const server = new Module(serverPath, module);
    server.filename = serverPath;
    server.paths = Module._nodeModulePaths(path.dirname(serverPath));
    server._compile(source, serverPath);
    return server.exports;
}

module.exports = { run, patch, PATCHES, STARVING_AHEAD_BYTES };

if (require.main === module) {
    run(process.env.STREMIO_SERVER_JS || path.join(__dirname, 'server.js'));
}
