/* SPDX-License-Identifier: GPL-2.0 WITH Linux-syscall-note */
#ifndef SHYPER_UAPI_H
#define SHYPER_UAPI_H

#include <linux/ioctl.h>
#include <linux/types.h>

#define SHYPER_VERSION 2
#define SHYPER_PAGE_SIZE 4096
#define SHYPER_GENERIC_FID 0x20UL

/* The request and response live in the mapped control page. */
struct shyper_call {
	__u32 sequence;
	__u32 reserved;	/* must be zero */
	__s64 status;	/* Transport errno. The inner HVC result is in the page. */
};

#define SHYPER_SUBMIT _IOWR('S', 0, struct shyper_call)

#endif
