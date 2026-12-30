/* VM0 smoke tests for the synchronous HVC bridge and the independent UIO IRQ. */
#include <dirent.h>
#include <err.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <limits.h>
#include <poll.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

#include "shyper.h"

#define DEVICE "/dev/shyper"
#define HVC_VMM 1
#define HVC_VMM_LIST_VM 0
#define HVC_VMM_GET_VM_ID 8
#define CAP_PAGE_OFFSETS 1
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define CHECK(expr) do { if (!(expr)) errx(1, "check failed: %s", #expr); } while (0)

/* VM0 control page v2. The output starts immediately after the header. */
struct header {
	_Atomic uint32_t version, capabilities, request_seq, response_seq;
	_Atomic uint8_t fid, event;
	_Atomic uint64_t args[7], result;
};

struct vm_info {
	uint32_t id;
	char name[32];
	uint32_t type, state;
};

struct vm_list {
	uint64_t count;
	struct vm_info entries[8];
};

_Static_assert(SHYPER_SUBMIT == 0xc0105300 && sizeof(struct shyper_call) == 16, "ioctl");
_Static_assert(_Alignof(struct shyper_call) == 8 && offsetof(struct shyper_call, status) == 8, "status");
_Static_assert(offsetof(struct header, request_seq) == 8 && offsetof(struct header, response_seq) == 12, "sequences");
_Static_assert(offsetof(struct header, fid) == 16 && offsetof(struct header, event) == 17, "selector");
_Static_assert(offsetof(struct header, args) == 24 && offsetof(struct header, result) == 80, "registers");
_Static_assert(sizeof(struct header) == 88, "data offset");
_Static_assert(sizeof(struct vm_info) == 44 && sizeof(struct vm_list) == 360, "LIST_VM");

struct session {
	int fd;
	struct header *page;
};

static struct session open_session(void)
{
	int fd = open(DEVICE, O_RDWR);
	if (fd < 0)
		err(1, DEVICE);
	struct header *page = mmap(NULL, SHYPER_PAGE_SIZE, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
	if (page == MAP_FAILED)
		err(1, "mmap");
	CHECK(atomic_load_explicit(&page->version, memory_order_acquire) == SHYPER_VERSION);
	CHECK(page->capabilities == CAP_PAGE_OFFSETS);
	return (struct session){ fd, page };
}

static void close_session(struct session s)
{
	CHECK(munmap(s.page, SHYPER_PAGE_SIZE) == 0);
	CHECK(close(s.fd) == 0);
}

static int64_t submit(struct session s, uint32_t seq)
{
	struct shyper_call call = { .sequence = seq, .status = -1 };

	if (ioctl(s.fd, SHYPER_SUBMIT, &call) < 0)
		err(1, "SHYPER_SUBMIT");
	if (!call.status)
		CHECK(atomic_load_explicit(&s.page->response_seq, memory_order_acquire) == seq);
	return call.status;
}

static int64_t request(struct session s, uint32_t seq, uint8_t fid, uint8_t event, uint64_t offset)
{
	atomic_store_explicit(&s.page->fid, fid, memory_order_relaxed);
	atomic_store_explicit(&s.page->event, event, memory_order_relaxed);
	for (size_t i = 0; i < ARRAY_SIZE(s.page->args); i++)
		atomic_store_explicit(&s.page->args[i], i == 0 ? offset : 0, memory_order_relaxed);
	atomic_store_explicit(&s.page->request_seq, seq, memory_order_release);
	return submit(s, seq);
}

static void query(struct session s, uint32_t seq, uint8_t event, size_t offset)
{
	int64_t status = request(s, seq, HVC_VMM, event, offset);
	if (status)
		errx(1, "HVC transport status %" PRId64, status);
	uint64_t result = s.page->result;
	if (result)
		errx(1, "HVC event %u returned %#" PRIx64, event, result);
}

static void check_vmid(struct session s, size_t offset)
{
	/* Zero is a valid VMID, so poison the output before calling EL2. */
	volatile uint64_t *id = (uint64_t *)((uint8_t *)s.page + offset);
	*id = UINT64_MAX;
	query(s, 1, HVC_VMM_GET_VM_ID, offset);
	CHECK(*id == 0);
}

static void list_vms(struct session s)
{
	static const char *const types[] = { "OS", "Bare metal" };
	static const char *const states[] = { "Inactive", "Pending", "Active" };
	struct vm_list list;
	bool found_vm0 = false;

	query(s, 2, HVC_VMM_LIST_VM, sizeof(struct header));
	memcpy(&list, s.page + 1, sizeof(list));
	CHECK(list.count <= ARRAY_SIZE(list.entries));
	printf("%-6s %-32s %-12s STATE\n", "VMID", "NAME", "TYPE");
	for (size_t i = 0; i < list.count; i++) {
		const struct vm_info *vm = &list.entries[i];
		const char *type = vm->type < ARRAY_SIZE(types) ? types[vm->type] : "Unknown";
		const char *state = vm->state < ARRAY_SIZE(states) ? states[vm->state] : "Unknown";

		printf("%-6u %-32.32s %-12s %s\n", vm->id, vm->name, type, state);
		if (vm->id == 0)
			found_vm0 = true;
	}
	CHECK(found_vm0);
}

static void test_requests(struct session s)
{
	const size_t data = sizeof(struct header);
	const size_t last = SHYPER_PAGE_SIZE - sizeof(uint64_t);
	const int rw = PROT_READ | PROT_WRITE;

	check_vmid(s, last);
	list_vms(s);
	puts("VM0 GET_VMID and LIST_VM passed");

	CHECK(open(DEVICE, O_RDWR) == -1 && errno == EBUSY);
	CHECK(mmap(NULL, 2 * SHYPER_PAGE_SIZE, rw, MAP_SHARED, s.fd, 0) == MAP_FAILED);
	CHECK(mmap(NULL, SHYPER_PAGE_SIZE, rw, MAP_SHARED, s.fd, SHYPER_PAGE_SIZE) == MAP_FAILED);
	CHECK(mmap(NULL, SHYPER_PAGE_SIZE, rw, MAP_PRIVATE, s.fd, 0) == MAP_FAILED);

	struct shyper_call invalid = { .sequence = 3, .reserved = 1 };
	CHECK(ioctl(s.fd, SHYPER_SUBMIT, &invalid) == -1 && errno == EINVAL);
	s.page->version = SHYPER_VERSION - 1;
	CHECK(request(s, 3, HVC_VMM, HVC_VMM_GET_VM_ID, data) == -EPROTONOSUPPORT);
	s.page->version = SHYPER_VERSION;
	CHECK(submit(s, 4) == -EINVAL); /* Sequence differs from the published request. */
	CHECK(request(s, 5, SHYPER_GENERIC_FID, 0, data) == -EINVAL);
	CHECK(request(s, 6, UINT8_MAX, 0, data) == -EOPNOTSUPP);
	CHECK(request(s, 7, HVC_VMM, UINT8_MAX, data) == -EOPNOTSUPP);
	CHECK(request(s, 8, HVC_VMM, HVC_VMM_LIST_VM, 0) == -EINVAL);
	CHECK(request(s, 9, HVC_VMM, HVC_VMM_LIST_VM, data + 1) == -EINVAL);
	CHECK(request(s, 10, HVC_VMM, HVC_VMM_LIST_VM, last) == -EINVAL);
	CHECK(request(s, 11, HVC_VMM, HVC_VMM_GET_VM_ID, UINT64_MAX - 7) == -EINVAL);
	CHECK(s.page->response_seq == 2);
	check_vmid(s, data);
	puts("VM0 HVC frame validation passed");
}

static void test_bridge(void)
{
	struct session s = open_session();
	check_vmid(s, sizeof(struct header));
	close_session(s);

	s = open_session();
	test_requests(s);

	/* The mapping must keep the session alive after close. */
	CHECK(close(s.fd) == 0);
	CHECK(open(DEVICE, O_RDWR) == -1 && errno == EBUSY);
	CHECK(munmap(s.page, SHYPER_PAGE_SIZE) == 0);
	s = open_session();
	check_vmid(s, sizeof(struct header));
	close_session(s);
	puts("VM0 bridge error handling passed");
}

static int open_uio(void)
{
	struct stat node, target;
	char path[PATH_MAX];
	DIR *dir = opendir("/sys/class/uio");
	if (!dir || stat("/sys/firmware/devicetree/base/vm_service", &node))
		err(1, "UIO device tree");

	for (struct dirent *entry; (entry = readdir(dir)); ) {
		snprintf(path, sizeof(path), "/sys/class/uio/%s/device/of_node", entry->d_name);
		if (stat(path, &target) || target.st_dev != node.st_dev || target.st_ino != node.st_ino)
			continue;
		snprintf(path, sizeof(path), "/dev/%s", entry->d_name);
		closedir(dir);
		int fd = open(path, O_RDWR);
		if (fd < 0)
			err(1, "%s", path);
		printf("VM0 /vm_service IRQ via %s\n", path);
		return fd;
	}
	errx(1, "no UIO device for /vm_service");
}

static void uio_irq(int fd, uint32_t enable)
{
	if (write(fd, &enable, sizeof(enable)) != sizeof(enable))
		err(1, "UIO IRQ control");
}

static void test_uio(bool wait)
{
	int fd = open_uio();
	if (wait) {
		struct pollfd pfd = { .fd = fd, .events = POLLIN };
		uint32_t count;

		uio_irq(fd, 1);
		int ready = poll(&pfd, 1, 5000);
		if (ready < 0)
			err(1, "UIO poll");
		if (!ready)
			errx(1, "UIO IRQ timed out");
		CHECK(pfd.revents & POLLIN);
		CHECK(read(fd, &count, sizeof(count)) == sizeof(count));
		uio_irq(fd, 1);
		printf("VM0 UIO IRQ count %u\n", count);
	} else {
		uio_irq(fd, 0);
		uio_irq(fd, 1);
		puts("VM0 UIO IRQ control passed");
	}
	CHECK(close(fd) == 0);
}

int main(int argc, char **argv)
{
	bool wait = argc == 3 && !strcmp(argv[2], "--wait");

	if (argc == 2 && !strcmp(argv[1], "list")) {
		struct session s = open_session();
		list_vms(s);
		close_session(s);
	} else if (argc == 2 && !strcmp(argv[1], "test")) {
		test_bridge();
	} else if ((argc == 2 || wait) && !strcmp(argv[1], "uio")) {
		test_uio(wait);
	} else {
		errx(1, "usage: shyper-test list|test|uio [--wait]");
	}
	return 0;
}
