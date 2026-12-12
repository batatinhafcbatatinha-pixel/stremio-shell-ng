const { test } = require('node:test');
const assert = require('node:assert/strict');
const { createPreparationRuntime, createLocationCache, patch, PATCHES } = require('../server-tuning');
const fs = require('node:fs');
const vm = require('node:vm');

function fixture() {
    let clock = 0, pieces = new Set(), free = 100 * 1024 ** 3;
    const events = [], selections = [];
    const file = { offset: 0, length: 100 * 1024 ** 2 };
    const engine = { infoHash: 'a'.repeat(40), torrent: { pieceLength: 1024 ** 2, files: [file] },
        bitfield: { get: i => pieces.has(i) }, options: {},
        select: (from, to) => { const s = { from, to, offset: 0 }; selections.push(s); return s; },
        deselect: s => selections.splice(selections.indexOf(s), 1),
        swarm: { resume() {}, downloadSpeed: () => 1024 ** 2 } };
    const api = createPreparationRuntime({ statfsSync: () => ({ bavail: free, bsize: 1 }) }, () => clock);
    function request(body = {}, index = '0') {
        let status, data;
        api.prepare({ params: { infoHash: engine.infoHash, idx: index }, body: { token: 'test-token', ...body } },
            { writeHead: code => status = code, end: text => data = JSON.parse(text) },
            () => engine, { getCachePath: () => '.', emit: (...args) => events.push(args) }, () => 0);
        return { status, ...data };
    }
    return { api, engine, file, events, selections, request, pieces,
        time: n => clock = n, free: n => free = n, close: () => request({cancel:true}) };
}

test('all bundle patches match once and produce valid JS', () => {
    const output = patch(fs.readFileSync(require('node:path').join(__dirname, '../server.js'), 'utf8'));
    assert.equal(output.applied.length, PATCHES.length);
    new vm.Script(output.source);
});
test('progress counts only contiguous pieces and respects file offsets', () => {
    const f = fixture();
    f.pieces.add(0); f.pieces.add(2);
    assert.equal(f.api.progress(f.engine, f.file), 1024 ** 2);
    f.file.offset = 512 * 1024;
    assert.equal(f.api.progress(f.engine, f.file), 512 * 1024);
});
test('unknown duration waits for full download; same lease does not select twice', () => {
    const f = fixture();
    assert.equal(f.request().fullDownload, true);
    assert.equal(f.request().ready, false);
    assert.equal(f.selections.length, 1);
    for (let i = 0; i < 100; i++) f.pieces.add(i);
    assert.equal(f.request().ready, true);
    f.close();
    assert.equal(f.selections.length, 0);
    assert.deepEqual(f.events.map(e => e[0]), ['stream-open', 'stream-close']);
});
test('known duration waits for safety buffer and measurement window', () => {
    const f = fixture();
    for (let i = 0; i < 50; i++) f.pieces.add(i);
    assert.equal(f.request({durationSeconds:200}).ready, false);
    f.time(9000);
    assert.equal(f.request({durationSeconds:200}).ready, true);
    f.close();
});
test('temporary cache budget reverts after lease expires', () => {
    const f = fixture();
    f.request();
    assert.equal(f.api.budget(1), f.file.length);
    f.time(31000); f.api.expire();
    assert.equal(f.api.budget(1), 1);
    assert.equal(f.api.active(f.engine.infoHash), false);
    assert.equal(f.selections.length, 0);
});
test('rejects low disk space, memory cache and invalid files without selecting', () => {
    const f = fixture();
    f.free(1);
    assert.equal(f.request().error, 'insufficient_disk_space');
    f.engine.buffer = 1;
    assert.equal(f.request().error, 'disk_cache_required');
    assert.equal(f.request({}, '99').error, 'invalid_file');
    assert.equal(f.request({token:'!'}).error, 'invalid_request');
    assert.equal(f.selections.length, 0);
});
test('a stale cancel does not cancel another viewer', () => {
    const f = fixture();
    f.request();
    f.request({token:'other-token',cancel:true});
    assert.equal(f.selections.length, 1);
    f.close();
});

test('packed progress stops at every gap, including invalidated pieces', () => {
    const f = fixture();
    const buffer = Buffer.alloc(16, 255);
    f.engine.bitfield = { buffer, get: i => !!(buffer[i >> 3] & (128 >> (i % 8))) };
    f.file.offset = 3;
    f.file.length = 999;
    f.engine.torrent.pieceLength = 10;
    for (let gap = 101; gap >= 0; gap--) {
        buffer.fill(255);
        buffer[gap >> 3] &= ~(128 >> (gap % 8));
        assert.equal(f.api.progress(f.engine, f.file), Math.max(0, Math.min(999, gap * 10 - 3)));
    }
});

test('drive list is looked up once, shared, and refreshed in the background', () => {
    let clock = 0, lookups = 0, pending = [];
    const cached = createLocationCache(() => clock, 60000);
    const lookup = cb => { lookups++; pending.push(cb); };
    const results = [];
    cached((err, v) => results.push(v), lookup);
    cached((err, v) => results.push(v), lookup);
    assert.equal(lookups, 1);
    pending.shift()(null, ['C:\\']);
    assert.deepEqual(results, [['C:\\'], ['C:\\']]);
    cached((err, v) => results.push(v), lookup);
    assert.equal(lookups, 1);
    clock = 61000;
    cached((err, v) => results.push(v), lookup);
    assert.equal(lookups, 2, 'stale list triggers one refresh');
    assert.equal(results.length, 4, 'stale list still answers at once');
    pending.shift()(null, ['C:\\', 'D:\\']);
    cached((err, v) => results.push(v), lookup);
    assert.deepEqual(results.at(-1), ['C:\\', 'D:\\']);
});
