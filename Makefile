# Compile
ARCH ?= aarch64
PROFILE ?= release
BOARD ?= tx2
# features, seperate with comma `,`
FEATURES =
export TEXT_START ?= 0x83000000

# CROSS_COMPILE can be set on the command line
export CROSS_COMPILE ?= aarch64-none-elf-
export CFLAGS := -ffreestanding -mgeneral-regs-only

# export CC for C-library cross compiling
ifneq ($(LLVM),)
unexport CROSS_COMPILE
export CC	= clang
LD			= ld.lld
AR			= llvm-ar
NM			= llvm-nm
READEL		= llvm-readelf
STRIP		= llvm-strip
OBJDUMP		= llvm-objdump
OBJCOPY		= llvm-objcopy
GDB			= lldb
else
export CC	= $(CROSS_COMPILE)gcc
LD			= $(CROSS_COMPILE)ld
AR			= $(CROSS_COMPILE)ar
NM			= $(CROSS_COMPILE)nm
READELF		= $(CROSS_COMPILE)readelf
STRIP		= $(CROSS_COMPILE)strip
OBJDUMP		= $(CROSS_COMPILE)objdump
OBJCOPY		= $(CROSS_COMPILE)objcopy
GDB			= ${CROSS_COMPILE}gdb
endif
QEMU = $(or $(wildcard /usr/bin/qemu-system-$(ARCH)),qemu-system-$(ARCH))
QEMU_MEM_PATH ?= /tmp

IMAGE=rtshyper_rs

# 内置 target 的产物目录按完整 triple 命名，不再是 target/${ARCH}/
TARGET_DIR=target/aarch64-unknown-none-softfloat/${PROFILE}

TFTP_SERVER ?= root@192.168.106.153:/tftp

UBOOT_IMAGE ?= RTShyperImage

CARGO_ACTION ?= build

# Cargo flags.
CARGO_FLAGS ?= --no-default-features --features "${BOARD},${FEATURES}"
ifeq (${PROFILE}, release)
CARGO_FLAGS += --release
else ifneq (${PROFILE}, debug)
$(error bad PROFILE: ${PROFILE})
endif

.PHONY: build cargo clippy upload qemu qemu-test-linux test-qemu tx2 pi4 run debug clean gdb

cargo:
	cargo fmt
	cargo ${CARGO_ACTION} ${CARGO_FLAGS}

clippy:
	$(MAKE) cargo CARGO_ACTION=clippy

build: cargo
	${OBJDUMP} --demangle -d ${TARGET_DIR}/${IMAGE} > ${TARGET_DIR}/t.asm
	${OBJCOPY} ${TARGET_DIR}/${IMAGE} -O binary ${TARGET_DIR}/${IMAGE}.bin

upload: build
	@mkimage -n ${IMAGE} -A arm64 -O linux -T kernel -C none -a $(TEXT_START) -e $(TEXT_START) -d ${TARGET_DIR}/${IMAGE}.bin ${TARGET_DIR}/${UBOOT_IMAGE}
	@echo "*** Upload Image ${UBOOT_IMAGE} ***"
	@scp ${TARGET_DIR}/${UBOOT_IMAGE} ${TFTP_SERVER}/${UBOOT_IMAGE}
	@echo "tftp 0x8a000000 \$${serverip}:${UBOOT_IMAGE}; bootm start 0x8a000000 - 0x80000000; bootm loados; bootm go"

VM0_KERNEL := build/qemu/Image
VM0_UBOOT := build/qemu/u-boot.bin
VM0_ROOT_DISK := build/qemu/root.img
VM0_TEST_DISK := build/qemu/test.img
VM0_DISKS := $(VM0_ROOT_DISK) $(VM0_TEST_DISK)

# Match relative and absolute paths to generated files. Leave external inputs
# and the original QEMU drive options untouched.
qemu_path = $(patsubst $(CURDIR)/%,%,$(abspath $(1)))
comma := ,

QEMU_NETDEV = user,id=n0,hostfwd=tcp::5555-:22
ifneq ($(filter run debug,$(MAKECMDGOALS)),)
ifeq ($(strip $(VM0_IMAGE_PATH)$(DISK)),)
export VM0_IMAGE_PATH := $(VM0_KERNEL)
DISK := $(VM0_ROOT_DISK),format=raw,snapshot=on
endif
DISK_PATH := $(firstword $(subst $(comma), ,$(DISK)))
VM0_DISK_TARGET := $(filter $(VM0_DISKS),$(call qemu_path,$(DISK_PATH)))
ifneq ($(VM0_DISK_TARGET),)
qemu: $(VM0_DISK_TARGET)
QEMU_NETDEV := user,id=n0,restrict=on
endif
endif

VM0_IMAGE_TARGET := $(call qemu_path,$(VM0_IMAGE_PATH))
qemu: $(filter $(VM0_KERNEL) $(VM0_UBOOT),$(VM0_IMAGE_TARGET))
	$(MAKE) build BOARD=qemu TEXT_START=0x40080000

$(VM0_UBOOT): scripts/qemu-common.sh $(wildcard scripts/qemu-uboot/*)
	scripts/qemu-uboot/build.sh

VM0_IMAGES := $(VM0_KERNEL) $(VM0_DISKS)
VM0_SOURCES := scripts/qemu-common.sh $(wildcard tests/qemu/*) \
    $(addprefix drivers/linux/shyper_bridge/,Makefile shyper.h shyper_bridge.c) \
    tools/shyper-test/Makefile tools/shyper-test/shyper-test.c
qemu-test-linux: $(VM0_IMAGES)

$(VM0_IMAGES) &: $(VM0_SOURCES)
	tests/qemu/build.sh

ifeq ($(VM0_IMAGE_TARGET),$(VM0_UBOOT))
test-qemu: $(VM0_UBOOT)
UBOOT_MARKERS := 'U-Boot ' 'Retrieving file: /boot/Image'
endif

# Finish shared images in the parent make before the recursive run starts.
test-qemu: qemu-test-linux
	$(MAKE) run VM0_IMAGE_PATH="$(or $(VM0_IMAGE_PATH),$(VM0_KERNEL))" \
	    DISK=$(VM0_TEST_DISK),format=raw,snapshot=on QEMU="timeout 45s $(QEMU)" \
	    QEMU_SERIAL_OPTIONS="-chardev stdio,id=uart,logfile=build/qemu/serial.log -serial chardev:uart"
	@! grep -Ei 'VM0 test FAILED|Kernel panic|panicked at|Oops:' build/qemu/serial.log
	@# Both the normal and HugeTLB-exhausted queries must list QEMU's VM0.
	@test "$$(grep -Ec '^0[[:space:]]+supervisor[[:space:]]' build/qemu/serial.log)" -ge 2 || \
	    { echo 'Expected supervisor in both VM lists'; exit 1; }
	@for marker in $(UBOOT_MARKERS) 'VM0 /dev/vda1 SHA256 verified' \
	    'VM0 GET_VMID and LIST_VM passed' 'VM0 HVC frame validation passed' \
	    'VM0 bridge error handling passed' 'VM0 bridge reload passed' 'VM0 HugeTLB 2M and 32M passed' \
	    'VM0 UIO IRQ control passed' 'VM0 BusyBox test passed' 'Hypervisor shutdown'; do \
	    grep -qF "$$marker" build/qemu/serial.log || { echo "Missing $$marker"; exit 1; }; \
	done

tx2:
	$(MAKE) upload BOARD=tx2 TEXT_START=0x83000000

pi4:
	$(MAKE) upload BOARD=pi4 TEXT_START=0xF0080000
	scp ./image/pi4_fin.dtb ${TFTP_SERVER}/pi4_dtb

ifeq ($(ARCH),aarch64)
QEMU_OPTIONS = -object memory-backend-file,id=ram,size=8G,mem-path=$(QEMU_MEM_PATH),share=on \
    -machine virt,virtualization=on,gic-version=2,memory-backend=ram -m 8g -cpu cortex-a57 -smp 4
else
$(error bad arch: $(ARCH))
endif

QEMU_OPTIONS += -display none -global virtio-mmio.force-legacy=false -kernel ${TARGET_DIR}/${IMAGE}.bin

QEMU_SERIAL_OPTIONS = -serial mon:stdio #\
	-serial telnet:localhost:12345,server
QEMU_OPTIONS += $(QEMU_SERIAL_OPTIONS)

QEMU_NETWORK_OPTIONS = -netdev $(QEMU_NETDEV) -device virtio-net-device,bus=virtio-mmio-bus.24,netdev=n0
QEMU_OPTIONS += $(QEMU_NETWORK_OPTIONS)

ifneq ($(DISK),)
QEMU_DISK_OPTIONS = -drive file=${DISK},if=none,id=x0 -device virtio-blk-device,drive=x0,bus=virtio-mmio-bus.25
QEMU_OPTIONS += $(QEMU_DISK_OPTIONS)
else ifneq ($(filter run debug,$(MAKECMDGOALS)),)
$(warning DISK is not offered)
endif

run: qemu
	TMPDIR="$(QEMU_MEM_PATH)" ${QEMU} ${QEMU_OPTIONS}

debug: QEMU_OPTIONS += -s -S
debug: run

gdb:
	${GDB} -x gdb/${ARCH}.gdb

clean:
	cargo clean
