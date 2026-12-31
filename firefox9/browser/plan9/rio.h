/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

#ifndef widget_plan9_rio_h
#define widget_plan9_rio_h

#include <stddef.h>
#include <stdint.h>

// The Rust crate in rio/, where all of this is described.
extern "C" {
struct RioLayer;

struct RioRect {
  int32_t x, y, width, height;
};

enum class RioKind : int32_t {
  Move,
  Press,
  Release,
  Wheel,
  KeyDown,
  KeyUp,
  Resize,
  Close,
};

struct RioEvent {
  RioKind kind;
  int32_t x, y;
  uint32_t buttons, button, clicks;
  int32_t wheel;
  uint32_t key, text;
  bool repeat;
  uint32_t modifiers;  // 1 shift, 2 control, 4 alt
};

bool rio_open();
RioRect rio_size();
void rio_listen(void (*aTo)(const RioEvent*));
const RioLayer* rio_layer_new();
void rio_layer_free(const RioLayer*);
void rio_layer_raise(const RioLayer*);
void rio_layer_place(const RioLayer*, RioRect, bool aVisible, bool aOpaque);
uint32_t* rio_layer_begin(const RioLayer*, int32_t aWidth, int32_t aHeight);
void rio_layer_end(const RioLayer*, const RioRect* aParts, size_t aCount);
const RioLayer* rio_layer_at(int32_t aX, int32_t aY);
const char* rio_key_code(uint32_t aKey, size_t* aLength);
void rio_set_title(const char*, size_t);
void rio_set_cursor(const uint8_t (*aCursor)[72]);
void rio_read_snarf(void (*aTo)(void*, const char*, size_t), void*);
void rio_write_snarf(const char*, size_t);
void rio_choose_suggestion(int32_t aMode, const char* aFolder, size_t,
                           const char* aName, size_t,
                           void (*aTo)(void*, const char*, size_t), void*);
const char* rio_choose(int32_t aMode, const char* aFolder, size_t,
                       const char* aAnswer, size_t, bool* aExists,
                       void (*aTo)(void*, const char*, size_t), void*);
}

#endif
