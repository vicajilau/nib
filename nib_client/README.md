# nib_client

Nib companion app (Flutter): use your tablet as a stylus-ready second display for GNOME.

It decodes the video stream from the Nib host and sends touch and stylus input back, over the USB
cable through `adb reverse`. Android works; the iOS video decoder is not implemented yet.

See [Building & Running](../README.md#building--running) in the main README.
