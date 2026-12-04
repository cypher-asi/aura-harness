### Desktop thumbnail tests wait for the decoder instead of sleeping

##### Fixed

- The desktop tests that wait for an image thumbnail
  (`a_sent_images_thumbnail_is_decoded_and_painted`,
  `a_waiting_images_thumbnail_is_painted_in_the_strip`, the native chat
  snapshot and the thumbnail cache's own tests) now block until the
  decoder thread answers, then draw the frame that takes the thumbnail.
  Before, they slept and polled for up to a second and could fail under
  load.
