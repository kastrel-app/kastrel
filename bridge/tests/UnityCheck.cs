using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;

static partial class Program
{
    /// <summary>unity/ stands in for Unity: every type and member in it has to be Unity's own, exactly so.</summary>
    static void UnityCheck()
    {
        Section("the stand-in of Unity");
        var real = typeof(Program).Assembly.GetCustomAttributes<AssemblyMetadataAttribute>().Single(a => a.Key == "UnityEngine").Value;
        var standIn = typeof(UnityEngine.Object).Assembly.Location;
        Check(File.Exists(real), "Unity's own UnityEngine.dll is there to compare with");
        var runtime = Path.GetDirectoryName(typeof(object).Assembly.Location);
        var problems = new List<string>();
        using (var unityContext = new MetadataLoadContext(new PathAssemblyResolver(Directory.GetFiles(runtime, "*.dll").Concat(new[] { real }))))
        using (var standInContext = new MetadataLoadContext(new PathAssemblyResolver(Directory.GetFiles(runtime, "*.dll").Concat(new[] { standIn }))))
        {
            var unity = unityContext.LoadFromAssemblyPath(real);
            var types = standInContext.LoadFromAssemblyPath(standIn).GetExportedTypes().Where(t => t.Namespace != null && t.Namespace.StartsWith("UnityEngine")).ToList();
            Check(types.Count > 5, "it has types");
            foreach (var t in types)
            {
                var u = unity.GetType(t.FullName);
                if (u == null) { problems.Add(t.FullName + " is not Unity's"); continue; }
                if (Name(t.BaseType) != Name(u.BaseType)) problems.Add(t.FullName + " derives from " + Name(u.BaseType) + " in Unity");
                var members = new HashSet<string>(Members(u));
                foreach (var m in Members(t))
                    if (!members.Contains(m)) problems.Add(t.FullName + ": Unity has no " + m);
            }
        }
        Check(problems.Count == 0, "with Unity's members exactly" + (problems.Count == 0 ? "" : ":\n      " + string.Join("\n      ", problems)));
    }

    static string Name(Type t)
    {
        if (t == null) return "";
        if (t.IsGenericParameter) return t.Name;
        if (!t.IsGenericType) return t.FullName ?? t.Name;
        return t.GetGenericTypeDefinition().FullName + "<" + string.Join(",", t.GetGenericArguments().Select(Name)) + ">";
    }

    static IEnumerable<string> Members(Type t)
    {
        const BindingFlags flags = BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;
        string Params(ParameterInfo[] ps) { return string.Join(", ", ps.Select(p => Name(p.ParameterType) + " " + p.Name)); }
        foreach (var c in t.GetConstructors(flags)) yield return "constructor(" + Params(c.GetParameters()) + ")";
        foreach (var m in t.GetMethods(flags).Where(m => !m.IsSpecialName || m.Name.StartsWith("op_")))
            yield return "method " + (m.IsStatic ? "static " : "") + Name(m.ReturnType) + " " + m.Name + (m.IsGenericMethodDefinition ? "<" + m.GetGenericArguments().Length + ">" : "") + "(" + Params(m.GetParameters()) + ")";
        foreach (var p in t.GetProperties(flags)) yield return "property " + Name(p.PropertyType) + " " + p.Name;
        foreach (var f in t.GetFields(flags)) yield return "field " + (f.IsStatic ? "static " : "") + Name(f.FieldType) + " " + f.Name;
        foreach (var e in t.GetEvents(flags)) yield return "event " + Name(e.EventHandlerType) + " " + e.Name;
    }
}
