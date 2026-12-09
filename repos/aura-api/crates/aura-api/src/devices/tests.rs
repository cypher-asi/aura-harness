use super::*;

#[test]
fn the_relay_tables_are_the_codes_aura_db_gave_out() {
    for table in [STATES, COMMANDS] {
        assert!(
            aura_db::ASSIGNED.contains(&(table.code(), table.name())),
            "{} ({}) is not in aura_db::ASSIGNED",
            table.name(),
            table.code()
        );
    }
}

#[test]
fn a_command_key_reads_back_only_for_its_device() {
    let (device, other, command) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let key = command_key(device, command);
    assert_eq!(key.len(), 32);
    assert_eq!(command_of(device, &key), Some(command));
    assert_eq!(command_of(other, &key), None);
    assert_eq!(command_of(device, device.as_bytes()), None, "a state key");
}

#[tokio::test]
async fn memory_devices_keep_orgs_and_devices_apart() {
    let devices = MemoryDevices::default();
    let ours = Tenant {
        org_id: Uuid::now_v7(),
        user_id: Uuid::now_v7(),
    };
    let theirs = Tenant {
        org_id: Uuid::now_v7(),
        user_id: Uuid::now_v7(),
    };
    let (desk, laptop) = (Uuid::now_v7(), Uuid::now_v7());
    devices.publish(ours, desk, b"{}".to_vec()).await.unwrap();
    devices.publish(ours, laptop, b"{}".to_vec()).await.unwrap();
    let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
    devices
        .put_command(ours, desk, second, b"2".to_vec())
        .await
        .unwrap();
    devices
        .put_command(ours, desk, first, b"1".to_vec())
        .await
        .unwrap();
    devices
        .put_command(ours, laptop, first, b"x".to_vec())
        .await
        .unwrap();

    assert_eq!(devices.states(ours).await.unwrap().len(), 2);
    assert!(devices.states(theirs).await.unwrap().is_empty());
    assert!(!devices.known(theirs, desk).await.unwrap());
    let waiting = devices.commands(ours, desk).await.unwrap();
    assert_eq!(
        waiting,
        vec![(first, b"1".to_vec()), (second, b"2".to_vec())]
    );

    devices.take_command(ours, desk, first).await.unwrap();
    devices.forget(ours, laptop).await.unwrap();
    assert_eq!(devices.commands(ours, desk).await.unwrap().len(), 1);
    assert!(devices.commands(ours, laptop).await.unwrap().is_empty());
    assert!(!devices.known(ours, laptop).await.unwrap());
}
