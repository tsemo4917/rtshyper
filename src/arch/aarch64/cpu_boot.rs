// Only Aff3 and Aff2:Aff0 identify the core. Pass the original MPIDR to PSCI.
fn affinity(mpidr: usize) -> usize {
    mpidr & 0xff_00ff_ffff
}

pub(super) fn validate_cpu_ids(ids: impl ExactSizeIterator<Item = usize>, capacity: usize, boot_mpidr: usize) {
    // Validate the entire list before any secondary can enter the all-core barrier.
    let count = ids.len();
    assert!(count > 0, "physical CPU list is empty");
    assert!(count <= capacity, "{count} physical CPUs exceed CORE_NUM {capacity}");
    // All current boards route GIC interrupts by logical ID within the boot cluster.
    let cluster = affinity(boot_mpidr) & !0xff;
    for (id, mpidr) in ids.enumerate() {
        let actual = affinity(mpidr);
        let expected = cluster | id;
        if actual == expected {
            continue;
        }
        // The validated prefix contains exactly the affinities in this range.
        if (cluster..expected).contains(&actual) {
            panic!("duplicate hardware ID {mpidr:#x} for CPU {id}");
        }
        panic!("GIC mapping mismatch for CPU {id} (hardware ID {mpidr:#x}), expected affinity {expected:#x}");
    }
}
