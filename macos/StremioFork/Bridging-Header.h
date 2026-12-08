// The Rust core's C ABI (stremio-mobile/core/src/ffi.rs), built by
// build-core.sh. Returned strings are freed with sf_free_string.
#ifndef STREMIO_FORK_BRIDGING_HEADER_H
#define STREMIO_FORK_BRIDGING_HEADER_H

#include <stdbool.h>
#include <stdint.h>

char *sf_start_server(const char *web_dir, bool tv);
bool sf_set_streaming_server(const char *url);
char *sf_on_web_message(const char *message);
char *sf_on_mpv_property(const char *name, const char *kind, const char *value);
char *sf_on_mpv_event(int64_t event);
void sf_set_picture_in_picture(bool supported);
char *sf_pip_changed(bool on);
void sf_free_string(char *value);

#endif
