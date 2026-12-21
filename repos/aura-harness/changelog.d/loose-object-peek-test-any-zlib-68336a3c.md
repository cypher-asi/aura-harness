### New cloud machines get the current node again

##### Fixed

- New cloud machines start with the current node build again. Since 20 December every new machine got the build of that day, which cannot take a model selection, so members on them stopped with "Cloud VM model refused (403)". A test that only failed on GitHub's runners (their git writes object files with a different zlib) had kept the cloud image from being published.
