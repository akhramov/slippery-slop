/* Part of emacs9, GNU Emacs for 9front.
   Copyright (C) 2027 Artem Khramov
   SPDX-License-Identifier: GPL-3.0-or-later

   What Emacs' C code for Haiku needs of Haiku. It is in support/ports.rs.  */

#ifndef EMACS9_OS_H
#define EMACS9_OS_H

#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <sys/types.h>

typedef int8_t int8;
typedef uint8_t uint8;
typedef int16_t int16;
typedef uint16_t uint16;
typedef int32_t int32;
typedef uint32_t uint32;
/* As in Haiku, where they are the type that printf has for them.  */
typedef long int int64;
typedef unsigned long int uint64;

typedef int32 status_t;
typedef int64 bigtime_t;
typedef int32 port_id;
typedef int32 team_id;
typedef int32 thread_id;

enum
  {
    B_OK = 0,
    B_ERROR = -1,

    B_NO_MEMORY = INT_MIN,
    B_PERMISSION_DENIED = INT_MIN + 2,
    B_BAD_VALUE = INT_MIN + 5,
    B_TIMED_OUT = INT_MIN + 9,
    B_WOULD_BLOCK = INT_MIN + 11,
    B_BUSY = INT_MIN + 14,
    B_FILE_ERROR = INT_MIN + 0x6000,
    B_ENTRY_NOT_FOUND = INT_MIN + 0x6003,
    B_NO_MORE_FDS = INT_MIN + 0x600a,
    B_LINK_LIMIT = INT_MIN + 0x600c,
    B_ALREADY_RUNNING = INT_MIN + 0x2003,
  };

enum
  {
    B_RELATIVE_TIMEOUT = 0x8,
    B_TIMEOUT = 0x8,
    B_ABSOLUTE_TIMEOUT = 0x10,
  };

enum { B_OBJECT_TYPE_PORT = 2 };
enum { B_EVENT_READ = 1 };

typedef struct object_wait_info
{
  int32 object;
  uint16 type;
  uint16 events;
} object_wait_info;

extern bigtime_t system_time (void);
extern void debugger (char const *);

extern port_id create_port (int32, char const *);
extern ssize_t port_buffer_size_etc (port_id, uint32, bigtime_t);
extern ssize_t read_port (port_id, int32 *, void *, size_t);
extern ssize_t read_port_etc (port_id, int32 *, void *, size_t, uint32,
			      bigtime_t);
extern status_t write_port (port_id, int32, void const *, size_t);

extern ssize_t wait_for_objects (object_wait_info *, int);
extern ssize_t wait_for_objects_etc (object_wait_info *, int, uint32,
				     bigtime_t);

#endif /* EMACS9_OS_H */
