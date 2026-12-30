// SPDX-License-Identifier: GPL-2.0-only
/* VM0 bridge for the RT-Shyper generic HVC. */
#include <linux/arm-smccc.h>
#include <linux/capability.h>
#include <linux/fs.h>
#include <linux/miscdevice.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/uaccess.h>

#include "shyper.h"

static_assert(PAGE_SIZE == SHYPER_PAGE_SIZE);
static_assert(sizeof(struct shyper_call) == 16);
static_assert(__alignof__(struct shyper_call) == 8);
static_assert(offsetof(struct shyper_call, sequence) == 0);
static_assert(offsetof(struct shyper_call, reserved) == 4);
static_assert(offsetof(struct shyper_call, status) == 8);
static_assert(SHYPER_SUBMIT == 0xc0105300);

#define HVC_GENERIC	(SHYPER_GENERIC_FID << 8)
#define OP_REGISTER	1
#define OP_UNREGISTER	2
#define OP_SUBMIT	3

static DEFINE_MUTEX(bridge_lock);
static struct page *control_page;

static long shyper_hvc(u32 op, unsigned long arg, unsigned long version)
{
	struct arm_smccc_res res;

	/* hvc #0 with the RT-Shyper FID/event in x7 and operation in x0. */
	arm_smccc_1_1_hvc(op, arg, version, 0UL, 0UL, 0UL, 0UL,
			  HVC_GENERIC, &res);
	return (long)res.a0;
}

static int shyper_open(struct inode *inode, struct file *file)
{
	struct page *page;
	long ret;

	if (!capable(CAP_SYS_ADMIN))
		return -EPERM;

	guard(mutex)(&bridge_lock);
	if (control_page)
		return -EBUSY;

	page = alloc_page(GFP_KERNEL | __GFP_ZERO);
	if (!page)
		return -ENOMEM;

	/* Linux's physical address is an IPA in VM0. */
	ret = shyper_hvc(OP_REGISTER, page_to_phys(page), SHYPER_VERSION);
	if (ret) {
		__free_page(page);
		return ret;
	}
	control_page = page;
	return 0;
}

static int shyper_mmap(struct file *file, struct vm_area_struct *vma)
{
	if (!(vma->vm_flags & VM_SHARED) || (vma->vm_flags & VM_EXEC) ||
	    vma->vm_pgoff || vma->vm_end - vma->vm_start != PAGE_SIZE)
		return -EINVAL;

	vm_flags_mod(vma, VM_DONTEXPAND | VM_DONTDUMP, VM_MAYEXEC);
	return vm_insert_page(vma, vma->vm_start, control_page);
}

static long shyper_ioctl(struct file *file, unsigned int cmd, unsigned long arg)
{
	struct shyper_call __user *user = (void __user *)arg;
	struct shyper_call call;

	if (cmd != SHYPER_SUBMIT)
		return -ENOTTY;
	if (copy_from_user(&call, user, sizeof(call)))
		return -EFAULT;
	if (call.reserved)
		return -EINVAL;

	scoped_guard(mutex, &bridge_lock)
		call.status = shyper_hvc(OP_SUBMIT, call.sequence, 0);

	return copy_to_user(user, &call, sizeof(call)) ? -EFAULT : 0;
}

static int shyper_release(struct inode *inode, struct file *file)
{
	long ret;

	/* VMAs and in-flight ioctls hold file references until they finish. */
	guard(mutex)(&bridge_lock);
	ret = shyper_hvc(OP_UNREGISTER, page_to_phys(control_page), 0);
	if (ret) {
		/* EL2 may still use the page. Keep it and block reload/reuse. */
		__module_get(THIS_MODULE);
		pr_err("shyper: unregister failed (%ld), control page quarantined\n", ret);
		return ret;
	}
	__free_page(control_page);
	control_page = NULL;
	return 0;
}

static const struct file_operations shyper_fops = {
	.owner = THIS_MODULE,
	.open = shyper_open,
	.mmap = shyper_mmap,
	.unlocked_ioctl = shyper_ioctl,
	.release = shyper_release,
};

static struct miscdevice shyper_device = {
	.minor = MISC_DYNAMIC_MINOR,
	.name = "shyper",
	.fops = &shyper_fops,
	.mode = 0600,
};
module_misc_device(shyper_device);

MODULE_LICENSE("GPL");
MODULE_DESCRIPTION("RT-Shyper VM0 control page and generic HVC bridge");
