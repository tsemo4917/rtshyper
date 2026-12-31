#[path = "../src/arch/aarch64/cpu_boot.rs"]
mod cpu_boot;

use cpu_boot::validate_cpu_ids;

const CPUS: [usize; 4] = [0x80000100, 0x80000101, 0x80000102, 0x80000103];

#[test]
fn accepts_configured_cores_within_capacity() {
    for capacity in [4, 8] {
        validate_cpu_ids(CPUS.into_iter(), capacity, 0x80000100);
    }
}

#[test]
fn matches_boot_cluster_across_affinity_levels() {
    let cores = [0x1_0002_0300, 0x1_0002_0301];
    validate_cpu_ids(cores.into_iter(), 4, 0x1_8002_0300);
}

#[test]
#[should_panic(expected = "GIC mapping mismatch for CPU 1 (hardware ID 0x2), expected affinity 0x1")]
fn rejects_reordered_cores() {
    validate_cpu_ids([0, 2, 1, 3].into_iter(), 4, 0x80000000);
}

#[test]
#[should_panic(expected = "GIC mapping mismatch for CPU 2 (hardware ID 0x3), expected affinity 0x2")]
fn rejects_gaps() {
    validate_cpu_ids([0, 1, 3].into_iter(), 4, 0);
}

#[test]
#[should_panic(expected = "GIC mapping mismatch for CPU 0 (hardware ID 0x80000100), expected affinity 0x0")]
fn rejects_wrong_boot_cluster() {
    validate_cpu_ids(CPUS.into_iter(), 4, 0);
}

#[test]
#[should_panic(expected = "GIC mapping mismatch for CPU 1 (hardware ID 0x1), expected affinity 0x101")]
fn rejects_secondary_outside_boot_cluster() {
    validate_cpu_ids([0x100, 1].into_iter(), 4, 0x80000100);
}

#[test]
fn accepts_single_core() {
    validate_cpu_ids([0].into_iter(), 1, 0);
}

#[test]
#[should_panic(expected = "physical CPU list is empty")]
fn rejects_empty_list() {
    validate_cpu_ids([].into_iter(), 4, 0);
}

#[test]
#[should_panic(expected = "4 physical CPUs exceed CORE_NUM 3")]
fn rejects_excess_cores() {
    validate_cpu_ids(CPUS.into_iter(), 3, 0x80000100);
}

#[test]
#[should_panic(expected = "duplicate hardware ID 0x0 for CPU 2")]
fn rejects_duplicate_of_boot_core() {
    validate_cpu_ids([0, 1, 0].into_iter(), 4, 0);
}

#[test]
#[should_panic(expected = "duplicate hardware ID 0x80000101 for CPU 2")]
fn rejects_secondary_aliases() {
    validate_cpu_ids([0x100, 0x101, 0x80000101].into_iter(), 4, 0x80000100);
}
