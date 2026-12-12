# Compress the portable DualSense-v3.glb without applying transforms to the control pivots.
# Usage: blender -b --factory-startup -P web/scripts/optimize-model.py -- <in.glb> <out.glb>
import sys
import bpy

src, dst = sys.argv[sys.argv.index("--") + 1 :]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=src)
bpy.context.scene.name = "DualSense"

bpy.ops.export_scene.gltf(
    filepath=dst,
    export_format="GLB",
    export_image_format="WEBP",
    export_image_quality=88,
    export_draco_mesh_compression_enable=True,
    export_draco_mesh_compression_level=10,
    export_draco_position_quantization=16,
    export_draco_normal_quantization=12,
    export_draco_texcoord_quantization=14,
    export_tangents=True,
    export_yup=True,
    export_apply=False,
)
