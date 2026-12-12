# Controller model

[![CI status](https://shieldcn.dev/github/ci/iamkaf/ds5-native.svg?workflow=ci.yml&branch=main&variant=outline&size=sm&font=geist)](https://github.com/iamkaf/ds5-native/actions/workflows/ci.yml)

`dualsense.glb` is an original reconstruction of the white DualSense made for ds5-native.
It has no third-party model licence.

Run [optimize-model.py](../../scripts/optimize-model.py) in Blender with the portable
`DualSense-v3.glb` as input to rebuild the demo asset with Draco geometry and WebP textures.
Keep the named controls and their pivots intact. [Twin](../twin.js) animates them in metres.
