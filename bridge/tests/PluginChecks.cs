using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Serialization;
using BepInEx;
using BepInEx.Bootstrap;
using BepInEx.Logging;
using HarmonyLib;
using Kastrel.ArchipelagoBridge;
using Kastrel.ArchipelagoBridge.Tests;

// ---- the games' own classes the recipes' triggers name

/// <summary>Lethal Company's terminal; its Start is the trigger of the recipe.</summary>
public class Terminal : UnityEngine.MonoBehaviour
{
    public static int Started;

    [MethodImpl(MethodImplOptions.NoInlining)]
    void Start() { Started++; }
}

/// <summary>R.E.P.O.'s main menu.</summary>
public class MainMenuOpen : UnityEngine.MonoBehaviour
{
    [MethodImpl(MethodImplOptions.NoInlining)]
    void Start() { }
}

/// <summary>Something a recipe can break on purpose.</summary>
public static class Broken
{
    public static bool Ready;
    public static void Throw() { throw new InvalidOperationException("the mod failed"); }
}

static partial class Program
{
    const BindingFlags Any = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static;
    static readonly List<string> log = new List<string>();
    static readonly string profile = Path.Combine(Path.GetTempPath(), "kastrel-bridge-checks-" + Guid.NewGuid().ToString("N"));

    /// <summary>The file Kastrel writes before the game starts (recipe.rs, instructions()).</summary>
    static string BridgeFile(Dictionary<string, object> b, Dictionary<string, string> values)
    {
        var lines = new List<string> { "# Written by Kastrel before the game starts. Do not edit.", "version=1" };
        foreach (var k in new[] { "host", "port", "slot", "password" }) lines.Add(k + "=" + values[k]);
        lines.Add("plugin=" + b["plugin"]);
        lines.Add("trigger=" + b["trigger"]);
        lines.Add("delay=" + Convert.ToSingle(b["delay"], CultureInfo.InvariantCulture).ToString(CultureInfo.InvariantCulture));
        lines.Add("timeout=" + Convert.ToSingle(b["timeout"], CultureInfo.InvariantCulture).ToString(CultureInfo.InvariantCulture));
        foreach (var (key, list) in new[] { ("wait", "wait"), ("guard", "guard"), ("step", "steps"), ("before_guard", "before_guard"), ("before_step", "before") })
            if (b.ContainsKey(list)) foreach (var v in Strings(b[list])) lines.Add(key + "=" + v);
        return string.Join("\n", lines) + "\n";
    }

    /// <summary>A recipe written here, in the file's own form.</summary>
    static string Recipe(string trigger, params string[] lines)
    {
        return "host=my.host\nport=38281\nslot=Mag\npassword=pw\ntrigger=" + trigger + "\n" + string.Join("\n", lines) + "\n";
    }

    /// <summary>
    /// A new game: the profile has the bridge file (or not), BepInEx loads the plugin and calls its
    /// Awake. Harmony is the real one; Unity is the stand-in in unity/.
    /// </summary>
    static void Start(string bridgeFile, params string[] loadedPlugins)
    {
        UnityPlayer.Reset();
        foreach (var owner in Harmony.GetAllPatchedMethods().ToList().SelectMany(m => Harmony.GetPatchInfo(m).Owners).Distinct().ToList())
            Harmony.UnpatchID(owner);
        typeof(Plugin).GetField("Active", Any).SetValue(null, null);
        log.Clear();

        if (Directory.Exists(profile)) Directory.Delete(profile, true);
        var state = Path.Combine(Path.Combine(profile, "_state"), "kastrel-local");
        Directory.CreateDirectory(state);
        if (bridgeFile != null) File.WriteAllText(Path.Combine(state, "archipelago-bridge.txt"), bridgeFile);
        BepInExPaths();
        Loaded(loadedPlugins);

        var plugin = (Plugin)FormatterServices.GetUninitializedObject(typeof(Plugin));
        var logger = new ManualLogSource("bridge");
        logger.LogEvent += (_, e) => log.Add(e.Level + ": " + e.Data);
        typeof(BaseUnityPlugin).GetField("<Logger>k__BackingField", BindingFlags.Instance | BindingFlags.NonPublic).SetValue(plugin, logger);
        Unity(plugin, "Awake");
    }

    /// <summary>Where BepInEx sits, as its preloader sets it in the game, before anything of BepInEx needs it.</summary>
    static void BepInExPaths()
    {
        typeof(Paths).GetMethod("SetExecutablePath", Any).Invoke(null, new object[] { Path.Combine(profile, "Game.exe"), Path.Combine(profile, "BepInEx") + Path.DirectorySeparatorChar, null, null });
    }

    /// <summary>The plugins BepInEx loaded. A method of its own: the Chainloader may only start up once the paths are set.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    static void Loaded(string[] plugins)
    {
        Chainloader.PluginInfos.Clear();
        foreach (var p in plugins) Chainloader.PluginInfos[p] = null;
    }

    static void Unity(object o, string method)
    {
        try { o.GetType().GetMethod(method, Any).Invoke(o, null); }
        catch (TargetInvocationException e) { throw e.InnerException; }
    }

    static Runner Active { get { return (Runner)typeof(Plugin).GetField("Active", Any).GetValue(null); } }

    /// <summary>A frame after the bridge's polling interval: it looks again.</summary>
    static void Frame()
    {
        if (Active != null) typeof(Runner).GetField("nextPoll", Any).SetValue(Active, 0.0);
        UnityPlayer.Frame();
    }

    /// <summary>The bridge's clock is the real one; instead of waiting, the moment it waits for is moved to now.</summary>
    static void Passed(string moment)
    {
        typeof(Runner).GetField(moment, Any).SetValue(Active, 0.0);
    }

    static bool Logged(string text) { return log.Any(l => l.Contains(text)); }

    static string Log { get { return string.Join(" | ", log); } }

    static IEnumerable<string> Patched
    {
        get
        {
            return Harmony.GetAllPatchedMethods().Select(m => (m, i: Harmony.GetPatchInfo(m)))
                .Select(p => p.m.DeclaringType.FullName + "." + p.m.Name + string.Concat(p.i.Prefixes.Select(x => " prefix " + x.PatchMethod.Name)) + string.Concat(p.i.Postfixes.Select(x => " postfix " + x.PatchMethod.Name)))
                .ToList();
        }
    }

    static void PluginChecks(Dictionary<string, Dictionary<string, object>> bridges)
    {
        BepInExPaths();
        try
        {
            Reading();
            Triggers();
            Waiting();
            WholeRecipes(bridges);
        }
        finally
        {
            if (Directory.Exists(profile)) Directory.Delete(profile, true);
        }
    }

    static void Reading()
    {
        Section("the plugin starts with the game");
        Start(null);
        Check(Logged("No Archipelago connection set in Kastrel for this profile.") && Active == null, "no file from Kastrel: it does nothing");

        Start(Recipe("start"));
        Check(Active == null && log.Count == 0, "a file without steps: nothing either");

        Start(Recipe("start", "step=call Broken::Throw()"));
        Check(Active != null && Active.Ins.Steps.Count == 1, "with steps it keeps the instructions");
        Check(UnityPlayer.KeptObjects.SequenceEqual(new[] { "KastrelArchipelagoBridge (HideAndDontSave)" }), "on an object of its own that survives scene changes");

        typeof(Paths).GetProperty("BepInExRootPath").SetValue(null, null, null);
        var plugin = (Plugin)FormatterServices.GetUninitializedObject(typeof(Plugin));
        var logger = new ManualLogSource("bridge");
        log.Clear();
        logger.LogEvent += (_, e) => log.Add(e.Level + ": " + e.Data);
        typeof(BaseUnityPlugin).GetField("<Logger>k__BackingField", BindingFlags.Instance | BindingFlags.NonPublic).SetValue(plugin, logger);
        Unity(plugin, "Awake");
        Check(Logged("Error: Could not read the instructions from Kastrel"), "a profile it cannot find is reported, not thrown: " + Log);

        Section("the file Kastrel writes");
        var ins = Instructions.Parse(new[]
        {
            "# a comment", "", "=no key", "no value", "host=h\r", "port=1", "slot=s = t", "password=", "plugin= APLC ", "trigger= method:A.B ",
            "delay=1.5", "timeout=nope", "wait=w", "guard=g", "step=s1", "step=s2", "before_guard=bg", "before_step=bs", "unknown=x",
        });
        Check(ins.Values["host"] == "h" && ins.Values["port"] == "1" && ins.Values["slot"] == "s = t" && ins.Values["password"] == "", "values run to the end of the line");
        Check(ins.Plugin == "APLC" && ins.Trigger == "method:A.B", "plugin and trigger without spaces around");
        Check(ins.Delay == 1.5f && ins.Timeout == 0f, "numbers; one that is none counts as 0");
        Check(ins.Wait.SequenceEqual(new[] { "w" }) && ins.Guard.SequenceEqual(new[] { "g" }) && ins.Steps.SequenceEqual(new[] { "s1", "s2" }), "conditions and steps in order");
        Check(ins.BeforeGuard.SequenceEqual(new[] { "bg" }) && ins.BeforeSteps.SequenceEqual(new[] { "bs" }), "and those before the trigger");
        Check(Instructions.Parse(new string[0]).Trigger == "start" && Instructions.Parse(new string[0]).Timeout == 20f, "without them: start right away, wait 20 seconds");
    }

    static void Triggers()
    {
        Section("the plugin waits for its trigger");
        Start(Recipe("start", "plugin=APLC", "step=call Broken::Throw()"));
        Frame();
        Check(!Logged("ready"), "not while the Archipelago mod is not loaded");
        Passed("armUntil");
        Frame();
        Check(Logged("Warning: Archipelago bridge gave up: the Archipelago mod APLC is not loaded. Connect in the game as usual."), "and gives up after a while: " + Log);
        log.Clear();
        Frame();
        Plugin.OnTrigger();
        Plugin.OnBefore();
        Check(log.Count == 0, "after that it does nothing at all");

        Start(Recipe("method:No.Such.Method", "step=call Broken::Throw()"));
        Frame();
        Passed("armUntil");
        Frame();
        Check(Logged("gave up: game method No.Such.Method not found"), "a game method that is not there: " + Log);
        Start(Recipe("method:Nodot", "step=call Broken::Throw()"));
        Frame();
        Passed("armUntil");
        Frame();
        Check(Logged("gave up: game method Nodot not found"), "nor a name that is no method");
        Start(Recipe("method:Terminal.NoSuch", "step=call Broken::Throw()"));
        Frame();
        Passed("armUntil");
        Frame();
        Check(Logged("gave up: game method Terminal.NoSuch not found"), "nor a method the type does not have");

        Start(Recipe("method:Terminal.Start", "plugin=APLC", "step=call Broken::Throw()"), "APLC");
        Frame();
        Check(Logged("Info: Archipelago bridge ready (method:Terminal.Start)."), "a game method: ready once the mod is loaded");
        Check(Patched.SequenceEqual(new[] { "Terminal.Start postfix OnTrigger" }), "it runs after that method: " + string.Join(", ", Patched));
        Frame();
        Check(!Logged("failed"), "nothing before the game calls it");
        var before = Terminal.Started;
        Unity(new Terminal(), "Start");
        Check(Terminal.Started == before + 1, "the game method itself runs as always");
        Frame();
        Check(Logged("Error: Archipelago bridge failed: InvalidOperationException: the mod failed"), "then the steps run, and an error in them is reported with what really went wrong: " + Log);

        Start(Recipe("scene:MainMenu", "step=call Broken::Throw()"));
        Frame();
        Check(Logged("ready (scene:MainMenu)"), "a scene: ready right away");
        UnityPlayer.LoadScene("Intro");
        Frame();
        Check(!Logged("failed"), "another scene does nothing");
        UnityPlayer.LoadScene("MainMenu");
        Frame();
        Check(Logged("failed"), "that scene runs the steps");

        Start(Recipe("start", "step=call Broken::Throw()"));
        Frame();
        Frame();
        Check(Logged("ready (start)") && Logged("failed"), "start: the steps run at once");

        Start(Recipe("start", "delay=60", "step=call Broken::Throw()"));
        Frame();
        log.Clear();
        UnityPlayer.Frame();
        UnityPlayer.Frame();
        Check(log.Count == 0, "it looks four times a second, not every frame");
        Frame();
        Check(log.Count == 0, "and waits the delay");
        Passed("fireAt");
        Active.Fire();
        Frame();
        Check(log.Count(l => l.Contains("failed")) == 1, "a second trigger while it waits changes nothing: " + Log);
    }

    static void Waiting()
    {
        Section("the plugin waits for the game, and checks first");
        Broken.Ready = false;
        Start(Recipe("start", "wait=istrue Broken::Ready", "step=call Broken::Throw()"));
        Frame();
        Frame();
        Check(!Logged("failed") && !Logged("timed out"), "it waits");
        Passed("deadline");
        Frame();
        Check(Logged("Warning: Archipelago bridge timed out waiting for: istrue Broken::Ready") && !Logged("Ready ("), "until it gives up: " + Log);

        Start(Recipe("start", "wait=istrue No.Such::Thing", "step=call Broken::Throw()"));
        Frame();
        Passed("deadline");
        Frame();
        Check(Logged("timed out waiting for: istrue No.Such::Thing (Type not found: No.Such)"), "saying why, when it knows: " + Log);

        Broken.Ready = true;
        Start(Recipe("start", "wait=istrue Broken::Ready", "guard=isfalse Broken::Ready", "step=call Broken::Throw()"));
        Frame();
        Frame();
        Check(Logged("Info: Archipelago bridge: nothing to do (isfalse Broken::Ready).") && !Logged("failed"), "a guard that does not hold: nothing happens: " + Log);

        Start(Recipe("method:Terminal.Start", "step=call Broken::Throw()", "before_guard=istrue Broken::Ready", "before_step=call Broken::Throw()"));
        Frame();
        Check(Patched.SequenceEqual(new[] { "Terminal.Start prefix OnBefore postfix OnTrigger" }), "steps before the trigger: also before the game method: " + string.Join(", ", Patched));
        Unity(new Terminal(), "Start");
        Check(Logged("Error: Archipelago bridge could not prepare the save: InvalidOperationException: the mod failed"), "an error there is reported, the game goes on: " + Log);

        Broken.Ready = false;
        Start(Recipe("method:Terminal.Start", "step=set x 1", "before_guard=istrue Broken::Ready", "before_step=call Broken::Throw()"));
        Frame();
        Unity(new Terminal(), "Start");
        Check(!Logged("prepare"), "a guard before the trigger that does not hold: nothing then");
    }

    /// <summary>The bundled recipes as Kastrel hands them over, from the start of the game to the connect.</summary>
    static void WholeRecipes(Dictionary<string, Dictionary<string, object>> bridges)
    {
        var values = new Dictionary<string, string> { { "host", "127.0.0.1" }, { "port", "5000" }, { "slot", "Mag" }, { "password", "pw" } };

        Section("Lethal Company, the whole way");
        APLC.APLCNetworking.Spawn();
        APLC.MultiworldHandler.Instance = null;
        APLC.NetworkBehaviourStandIn.Host = true;
        StartOfRound.Spawn();
        GameNetworkManager.Spawn();
        ES3.Files.Clear();
        ES3.Files["LCSaveFile1"] = new Dictionary<string, object> { { "ArchipelagoSlot", "Mag" }, { "ArchipelagoURL", "archipelago.gg" }, { "ArchipelagoPort", 38281 } };
        APLC.APLCNetworking.Sent = null;
        Start(BridgeFile(bridges["LethalCompany"], values), "APLC");
        Frame();
        Unity(new Terminal(), "Start");
        Check((string)ES3.Files["LCSaveFile1"]["ArchipelagoURL"] == "127.0.0.1" && (int)ES3.Files["LCSaveFile1"]["ArchipelagoPort"] == 5000, "the save of this slot is pointed at Kastrel before the terminal starts");
        Frame();
        Check(APLC.APLCNetworking.Sent == null, "the connect waits the recipe's delay");
        Passed("fireAt");
        Frame();
        var sent = APLC.APLCNetworking.Sent;
        Check(sent.HasValue && sent.Value.URL == "127.0.0.1" && sent.Value.Port == 5000 && sent.Value.Slot == "Mag" && sent.Value.Password == "pw", "then it connects: " + Log);
        Check(Logged("Info: Connecting to 127.0.0.1:5000 as Mag."), "and says so");

        Section("R.E.P.O., the whole way");
        RepoAP.Plugin.connection = new RepoAP.ArchipelagoConnection { Online = false };
        Start(BridgeFile(bridges["REPO"], values), "Automagic.ArchipelagoREPO");
        Frame();
        Unity(new MainMenuOpen(), "Start");
        Passed("fireAt");
        Frame();
        Check(RepoAP.Plugin.connection.Called == "127.0.0.1:5000/pw/Mag", "the main menu connects: " + Log);
    }
}
