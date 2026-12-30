# SPDX-License-Identifier: GPL-2.0-only
ifneq ($(KERNELRELEASE),)
obj-m := shyper_bridge.o
else

# Usage: make KDIR=/path/to/linux/build
ifndef KDIR
$(error Set KDIR to the target Linux kernel build directory)
endif

ARCH ?= arm64
ifeq ($(filter aarch64 arm64,$(shell uname -m)),)
CROSS_COMPILE ?= aarch64-linux-gnu-
endif
MO ?= build

.PHONY: all modules clean
all: modules

modules clean:
	$(MAKE) -C "$(KDIR)" ARCH="$(ARCH)" CROSS_COMPILE="$(CROSS_COMPILE)" \
		M="$(CURDIR)" MO="$(abspath $(MO))" $@

endif
