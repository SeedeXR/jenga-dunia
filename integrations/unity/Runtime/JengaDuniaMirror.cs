// A planar reflection for Jenga Dunia's water: once a frame, the scene seen from under the water's
// plane, drawn into a texture the water shader reads. Built-in pipeline and URP. MIT.
using UnityEngine;
using UnityEngine.Rendering;

namespace JengaDunia
{
    [ExecuteAlways, AddComponentMenu("Jenga Dunia/Planar reflection")]
    public class JengaDuniaMirror : MonoBehaviour
    {
        [Tooltip("The water's height (world Y)")] public float level;
        [Tooltip("The camera to mirror (none: the main one)")] public Camera view;
        [Range(0.1f, 1f), Tooltip("Texture size as a share of the screen")] public float scale = 0.5f;
        [Tooltip("The component whose reflection amount switches the pass off at 0")] public JengaDuniaEffects effects;
        Camera _mirror; RenderTexture _texture;

        void OnDisable()
        {
            if (_mirror != null) DestroyImmediate(_mirror.gameObject);
            if (_texture != null) { _texture.Release(); DestroyImmediate(_texture); }
            Shader.SetGlobalFloat("_JDMirrorOn", 0);
        }

        void LateUpdate() => Render();

        public void Render()
        {
            var from = view != null ? view : Camera.main;
            var on = from != null && (effects == null || effects.water.reflection > 0) && from.transform.position.y > level;
            Shader.SetGlobalFloat("_JDMirrorOn", 0);
            if (!on) return;
            if (_mirror == null)
            {
                _mirror = new GameObject("JD Mirror", typeof(Camera)) { hideFlags = HideFlags.HideAndDontSave }.GetComponent<Camera>();
                _mirror.enabled = false;
            }
            int w = Mathf.Max(16, (int)(from.pixelWidth * scale)), h = Mathf.Max(16, (int)(from.pixelHeight * scale));
            if (_texture == null || _texture.width != w || _texture.height != h)
            {
                if (_texture != null) { _texture.Release(); DestroyImmediate(_texture); }
                _texture = new RenderTexture(w, h, 24, RenderTextureFormat.DefaultHDR) { name = "JD Mirror" };
            }
            _mirror.CopyFrom(from);
            _mirror.enabled = false;
            _mirror.targetTexture = _texture;
            // Water draws itself on layer 4 (Water): not in its own mirror.
            _mirror.cullingMask = from.cullingMask & ~(1 << 4);
            var flip = Matrix4x4.identity; flip.m11 = -1; flip.m13 = 2 * level;
            _mirror.worldToCameraMatrix = from.worldToCameraMatrix * flip;
            // Cut everything below the water off with an oblique near plane.
            var m = _mirror.worldToCameraMatrix;
            var p = m.MultiplyPoint(new Vector3(0, level + 0.02f, 0)); var n = m.MultiplyVector(Vector3.up).normalized;
            _mirror.projectionMatrix = from.CalculateObliqueMatrix(new Vector4(n.x, n.y, n.z, -Vector3.Dot(p, n)));
            GL.invertCulling = true;
            try
            {
                if (GraphicsSettings.currentRenderPipeline == null) _mirror.Render();
                else
                {
                    var request = new RenderPipeline.StandardRequest { destination = _texture };
                    if (RenderPipeline.SupportsRenderRequest(_mirror, request)) RenderPipeline.SubmitRenderRequest(_mirror, request);
                    else return;
                }
            }
            finally { GL.invertCulling = false; }
            Shader.SetGlobalTexture("_JDMirror", _texture);
            Shader.SetGlobalFloat("_JDMirrorOn", 1);
        }
    }
}
