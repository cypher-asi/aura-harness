### Check capacity after a refused image build

##### Changed

- After Boxd refuses to create a staging machine, the image publisher checks the organization’s machine limit in the same region. Only a confirmed full inventory produces the inventory capacity diagnostic. No machine names or counts are returned.
