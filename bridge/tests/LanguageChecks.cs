using System;
using System.Collections.Generic;
using Kastrel.ArchipelagoBridge;

namespace Lang
{
    public enum Mode { Off, On }

    /// <summary>What the language checks reach by name.</summary>
    public class Target
    {
        public static Target Instance = new Target();
        public static int Number;
        public static Mode Kind;
        public static int? Maybe = 1;
        public static string Text { get; set; }
        public string Name { get; set; }
        public Target Child;

        public static string Choose(Mode mode) { return "mode " + mode; }
        public static string Wide(long value) { return "long " + value; }
        public static string Optional(int? value) { return value == null ? "none" : "some " + value; }
    }
}

static partial class Program
{
    /// <summary>The recipe language beyond what the bundled recipes use.</summary>
    static void Language()
    {
        Section("the recipe language");
        var s = new Script(new Dictionary<string, string> { { "host", "my.host" }, { "port", "38281" }, { "ratio", "1.5" }, { "flag", "true" } });
        string problem;

        s.Run("set Lang.Target::Number \"42\"");
        Check(Lang.Target.Number == 42, "text is turned into the number a field holds");
        s.Run("set Lang.Target::Kind \"on\"");
        Check(Lang.Target.Kind == Lang.Mode.On, "into an enum by name");
        s.Run("set Lang.Target::Kind 0");
        Check(Lang.Target.Kind == Lang.Mode.Off, "or by number");
        s.Run("set Lang.Target::Maybe 5");
        Check(Lang.Target.Maybe == 5, "into a nullable number");
        s.Run("set Lang.Target::Text \"static\"");
        Check(Lang.Target.Text == "static", "static properties are set");
        s.Run("set Lang.Target::Instance.Name \"named\"");
        Check(Lang.Target.Instance.Name == "named", "members of a value are set");
        s.Run("set v Lang.Target::Instance");
        s.Run("set v.Name \"through a name\"");
        Check(Lang.Target.Instance.Name == "through a name", "also through a name set before");
        Check(Fails(() => s.Run("set Lang.Target::Instance.Child.Name \"x\"")) is NullReferenceException, "setting on null is an error");
        var e = Fails(() => s.Run("set Lang.Target::Nope 1"));
        Check(e is MissingMemberException && e.Message == "Lang.Target has no member Nope", "a member that is not there");
        Check(Fails(() => s.Run("set No.Such::Thing 1")) is TypeLoadException, "a type that is not there");
        Check(Fails(() => s.Run("set incomplete")) is ArgumentException, "a step without value");
        Check(!s.Check("isnull Lang.Target::Nope", out problem) && problem == "Lang.Target has no member Nope", "reading one is a failed condition saying so");

        Check(s.Check("equal $port:long == 38281", out problem), "$value:long");
        Check(s.Check("equal $ratio:float == \"1.5\"", out problem), "$value:float (the language has no fractions, so compared as text)");
        Check(s.Check("istrue $flag:bool", out problem), "$value:bool");
        Check(s.Check("equal $host:other == \"my.host\"", out problem), "an unknown cast leaves the text");
        Check(!s.Check("istrue $nothing", out problem) && problem == "Unknown value: $nothing", "an unknown value");
        Check(!s.Check("istrue nothing.at.all", out problem) && problem == "Unknown name: nothing", "an unknown name");

        Check((string)s.Eval("Lang.Target::Choose(\"On\")") == "mode On", "an enum argument by name");
        Check((string)s.Eval("Lang.Target::Choose(1)") == "mode On", "or by number");
        Check((string)s.Eval("Lang.Target::Wide(5)") == "long 5", "a number widened to what the method takes");
        Check((string)s.Eval("Lang.Target::Optional(null)") == "none", "null for a nullable number");
        Check(Fails(() => s.Eval("Lang.Target::Choose(1, 2)")) is MissingMethodException, "no overload that fits");
        Check(Fails(() => s.Eval("new No.Such(1)")) is TypeLoadException, "new of a type that is not there");
        Check(Fails(() => s.Eval("new Lang.Target(1)")) is MissingMethodException, "new without a constructor that fits");
        Check(Fails(() => s.Eval("No.Such::Call()")) is TypeLoadException, "a call on a type that is not there");
        Check(Fails(() => s.Run("call nothing()")) is ArgumentException, "a call of nothing");

        Check(!s.Check("sometimes Lang.Target::Number", out problem) && problem == "unknown condition sometimes", "an unknown condition");
        Check(!s.Check("incomplete", out problem) && problem == "incomplete condition", "a condition without value");
        Check(!s.Check("equal 1", out problem) && problem == "equal needs two values separated by ==", "equal without ==");
        Check(s.Check("notequal 1 == 2", out problem) && !s.Check("notequal 1 == 1", out problem), "notequal");
        Check(s.Check("isfalse false || istrue nope", out problem) && problem == null, "the first alternative that holds wins");

        var destroyed = new KitObject();
        UnityEngine.Object.Destroy(destroyed);
        Check(Script.IsNull(destroyed) && !Script.IsNull(new KitObject()) && !Script.IsNull("text"), "a destroyed Unity object counts as null");
    }

    static Exception Fails(Action a)
    {
        try { a(); return null; }
        catch (System.Reflection.TargetInvocationException e) { return e.InnerException; }
        catch (Exception e) { return e; }
    }
}

public class KitObject : UnityEngine.MonoBehaviour
{
}
