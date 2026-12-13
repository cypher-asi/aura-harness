// The C ABI of `aura-ios` (platforms/ios/bridge/src/lib.rs), which runs
// the phone app. Every call is on the main thread, with the handle
// aura_create returned, until aura_destroy.
#pragma once
#include <stdbool.h>
#include <stdint.h>

// `api` is aura-api's origin, `zauth` zauth's; each empty (or NULL) is the
// production one: https://api.aura.ai, https://zauth.zero.tech.
void *aura_create(const char *api, const char *zauth, bool demo);
bool aura_attach_layer(void *handle, void *metal_layer, uint32_t width, uint32_t height);
void aura_destroy(void *handle);
bool aura_frame(void *handle, float width, float height, float scale,
                float top, float right, float bottom, float left);
char *aura_controls(void *handle);
void aura_free_string(char *text);
void aura_tap(void *handle, float x, float y);
bool aura_activate(void *handle, const char *key);
void aura_set_field(void *handle, int32_t field, const char *text);
void aura_focus(void *handle, int32_t field);
void aura_scroll(void *handle, float dy);
void aura_set_foreground(void *handle, bool foreground);
