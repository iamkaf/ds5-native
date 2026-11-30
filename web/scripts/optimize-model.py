# Re-exports the studio's controller model with Draco geometry and WebP textures (6.8 MB -> 1.2 MB).
# Usage: blender -b --factory-startup -P web/scripts/optimize-model.py -- <in.glb> <out.glb>
# The original is the Sketchfab download (see web/demo/assets/README.md); node and material names
# survive the round trip, which twin.js relies on.
import sys
import bpy

src, dst = sys.argv[sys.argv.index("--") + 1 :]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)

# A texture that is white everywhere equals glTF's default factor of 1, so it can go. The model has
# one (a 1-bit metal/roughness map) that Blender cannot write as WebP anyway.
for mat in bpy.data.materials:
    if not mat.use_nodes:
        continue
    for node in list(mat.node_tree.nodes):
        image = getattr(node, "image", None)
        if node.type != "TEX_IMAGE" or image is None:
            continue
        pixels = list(image.pixels)  # reading the pixels loads a packed image
        if pixels and min(pixels) >= 0.999:
            mat.node_tree.nodes.remove(node)
bpy.ops.export_scene.gltf(
    filepath=dst,
    export_format="GLB",
    export_image_format="WEBP",
    export_image_quality=88,
    export_draco_mesh_compression_enable=True,
    export_draco_mesh_compression_level=7,
    export_draco_position_quantization=16,
    export_draco_normal_quantization=12,
    export_draco_texcoord_quantization=14,
    export_tangents=False,
    export_yup=True,
    export_apply=False,
)
