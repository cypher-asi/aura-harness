### Cloud VMs launched through the new API sleep, wake and are destroyed through it

##### Changed

- A cloud VM that Aura launched through `/v1/cloud/launches` now sleeps, wakes and is destroyed through its launch, so the API's launch record always shows how the machine is. Waking waits until the node answers. Other machines, including ones launched before Aura last started, keep the old path.
