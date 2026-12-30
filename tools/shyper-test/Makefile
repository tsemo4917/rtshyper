ifeq ($(filter aarch64 arm64,$(shell uname -m)),)
CROSS_COMPILE ?= aarch64-linux-gnu-
endif
CC = $(CROSS_COMPILE)gcc
CFLAGS ?= -O2 -Wall -Wextra
SHYPER_INCLUDE ?= ../../drivers/linux/shyper_bridge
OUT_DIR ?= build
TARGET := $(OUT_DIR)/shyper-test

.PHONY: all clean
# Recompile this single file when switching compilers or header directories.
all: shyper-test.c $(SHYPER_INCLUDE)/shyper.h
	mkdir -p "$(OUT_DIR)"
	$(CC) -std=gnu11 -I"$(SHYPER_INCLUDE)" $(CPPFLAGS) $(CFLAGS) "$<" $(LDFLAGS) -static $(LDLIBS) -o "$(TARGET)"

clean:
	$(RM) "$(TARGET)"
