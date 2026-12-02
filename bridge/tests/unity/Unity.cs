// The parts of Unity the bridge uses, with Unity's own names and signatures, working outside the
// game. What Unity does natively is done here in the simplest way that behaves the same for it.
using System;
using System.Collections.Generic;
using Kastrel.ArchipelagoBridge.Tests;

namespace UnityEngine
{
    [Flags]
    public enum HideFlags
    {
        None = 0,
        HideInHierarchy = 1,
        HideInInspector = 2,
        DontSaveInEditor = 4,
        NotEditable = 8,
        DontSaveInBuild = 16,
        DontUnloadUnusedAsset = 32,
        DontSave = 52,
        HideAndDontSave = 61,
    }

    /// <summary>A Unity object: compares equal to null once destroyed, as in the game.</summary>
    public class Object
    {
        internal bool destroyed;

        public string name { get; set; }

        public HideFlags hideFlags { get; set; }

        public static void DontDestroyOnLoad(Object target)
        {
            if (target == null) throw new NullReferenceException();
            UnityPlayer.Kept.Add(target);
        }

        public static void Destroy(Object obj)
        {
            if ((object)obj != null) obj.destroyed = true;
        }

        /// <summary>Alive until destroyed; a component also dies with its game object.</summary>
        internal static bool Alive(Object o)
        {
            if ((object)o == null || o.destroyed) return false;
            var c = o as Component;
            return (object)c == null || (object)c.gameObject == null || !c.gameObject.destroyed;
        }

        public static implicit operator bool(Object exists)
        {
            return Alive(exists);
        }

        public static bool operator ==(Object x, Object y)
        {
            var a = Alive(x);
            var b = Alive(y);
            if (!a || !b) return a == b;
            return ReferenceEquals(x, y);
        }

        public static bool operator !=(Object x, Object y)
        {
            return !(x == y);
        }

        public override bool Equals(object other)
        {
            var o = other as Object;
            return (object)o != null ? this == o : other == null && !Alive(this);
        }

        public override int GetHashCode()
        {
            return base.GetHashCode();
        }
    }

    public class Component : Object
    {
        public GameObject gameObject { get; internal set; }
    }

    public class Behaviour : Component
    {
    }

    public class MonoBehaviour : Behaviour
    {
    }

    public sealed class GameObject : Object
    {
        internal readonly List<Component> components = new List<Component>();

        public GameObject(string name)
        {
            this.name = name;
            UnityPlayer.Created.Add(this);
        }

        public T AddComponent<T>() where T : Component
        {
            var c = (T)Activator.CreateInstance(typeof(T), true);
            c.gameObject = this;
            components.Add(c);
            return c;
        }
    }
}

namespace UnityEngine.Events
{
    public delegate void UnityAction<T0, T1>(T0 arg0, T1 arg1);
}

namespace UnityEngine.SceneManagement
{
    public enum LoadSceneMode
    {
        Single = 0,
        Additive = 1,
    }

    public struct Scene
    {
        readonly string sceneName;

        internal Scene(string sceneName)
        {
            this.sceneName = sceneName;
        }

        public string name { get { return sceneName; } }
    }

    public class SceneManager
    {
        public static event UnityEngine.Events.UnityAction<Scene, LoadSceneMode> sceneLoaded;

        internal static void Loaded(string scene)
        {
            var handler = sceneLoaded;
            if (handler != null) handler(new Scene(scene), LoadSceneMode.Single);
        }

        internal static void Forget()
        {
            sceneLoaded = null;
        }
    }
}
