# A test tree with three levels of detail, as an artist would hand it to the engines: one FBX holding
# Tree_LOD0 (fine), Tree_LOD1 and Tree_LOD2 (coarse), metres, +Y up on export, the trunk's foot at
# the origin. Unity's model importer turns *_LOD<n> meshes into a LODGroup; Unreal's FBX import with
# import_mesh_lods takes them as the static mesh's LODs.
# Usage: /Applications/Blender.app/Contents/MacOS/Blender -b --python scripts/blender/make_lod_tree.py -- out.fbx
import bpy, sys

out = sys.argv[sys.argv.index("--") + 1]
bpy.ops.wm.read_factory_settings(use_empty=True)
for lod, segments in enumerate((24, 10, 5)):
    bpy.ops.mesh.primitive_cylinder_add(vertices=segments, radius=0.25, depth=3.0, location=(0, 0, 1.5))
    trunk = bpy.context.active_object
    bpy.ops.mesh.primitive_cone_add(vertices=segments, radius1=2.0, depth=6.0, location=(0, 0, 6.0))
    crown = bpy.context.active_object
    trunk.select_set(True)
    bpy.context.view_layer.objects.active = crown
    bpy.ops.object.join()
    crown.name = crown.data.name = f"Tree_LOD{lod}"
    bpy.ops.object.select_all(action="DESELECT")
bpy.ops.export_scene.fbx(filepath=out, use_selection=False, apply_unit_scale=True, axis_forward="-Z", axis_up="Y")
print("wrote", out, [o.name for o in bpy.data.objects], [len(o.data.polygons) for o in bpy.data.objects])
