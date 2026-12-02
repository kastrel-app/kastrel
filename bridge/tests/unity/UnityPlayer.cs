using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using UnityEngine;
using UnityEngine.SceneManagement;

namespace Kastrel.ArchipelagoBridge.Tests
{
    /// <summary>Plays the part of the game's main loop: frames that call Update, and scene loads.</summary>
    public static class UnityPlayer
    {
        internal static readonly List<GameObject> Created = new List<GameObject>();
        internal static readonly List<Object> Kept = new List<Object>();

        /// <summary>One frame: Unity calls Update on every live component that has one.</summary>
        public static void Frame()
        {
            foreach (var go in Created.ToList())
            {
                if (!go) continue;
                foreach (var c in go.components.ToList())
                {
                    if (!c) continue;
                    var update = c.GetType().GetMethod("Update", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic, null, new System.Type[0], null);
                    if (update != null) update.Invoke(c, null);
                }
            }
        }

        /// <summary>The game loads a scene.</summary>
        public static void LoadScene(string name)
        {
            SceneManager.Loaded(name);
        }

        /// <summary>Game objects kept across scenes, by name, with their flags.</summary>
        public static IEnumerable<string> KeptObjects { get { return Kept.Where(o => o).Select(o => o.name + " (" + o.hideFlags + ")").ToList(); } }

        /// <summary>A new game: no objects, nobody listening for scenes.</summary>
        public static void Reset()
        {
            foreach (var o in Created) Object.Destroy(o);
            Created.Clear();
            Kept.Clear();
            SceneManager.Forget();
        }
    }
}
