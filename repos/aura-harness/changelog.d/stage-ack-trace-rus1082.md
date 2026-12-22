### Invalid runner stage acknowledgements

##### Fixed

- If HTTP 200 carries an invalid stage acknowledgement, the desktop shows the local stage trace and fixed text instead of the raw response. It enables no successor and does not retry automatically. Check the Git lease owner and compare the local journal with the remote queue before proceeding.
