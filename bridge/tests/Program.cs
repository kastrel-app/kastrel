using System;
using System.Collections.Generic;
using System.IO;
using System.Web.Script.Serialization;
using Kastrel.ArchipelagoBridge;

// ---- stand-ins with the same names and shapes as the real mods' classes ----

namespace APLC
{
    public struct ConnectionInfo
    {
        public string URL; public int Port; public string Slot; public string Password;
        public ConnectionInfo(string url, int port, string slot, string password) { URL = url; Port = port; Slot = slot; Password = password; }
    }
    public class MultiworldHandler { public static MultiworldHandler Instance; }
    public class MwState
    {
        public static ConnectionInfo? Created;
        public MwState(ConnectionInfo info) { Created = info; }
    }
    public class NetworkBehaviourStandIn { public bool IsServer { get { return Host; } } public static bool Host = true; }
    public class APLCNetworking : NetworkBehaviourStandIn
    {
        public static APLCNetworking Instance { get; private set; }
        public static ConnectionInfo? Sent;
        public static void Spawn() { Instance = new APLCNetworking(); }
        public void SendConnection(ConnectionInfo info) { Sent = info; }
    }
    public static class ChatHandler
    {
        static string _url; static int _port; static string _slot; static string _password;
        public static string Seen { get { return _url + ":" + _port + "/" + _slot + "/" + _password; } }
        public static void SetConnectionInfo(string url, int port, string slot, string password) { _url = url; _port = port; _slot = slot; _password = password; }
    }
}

/// <summary>The save library of the game: same overload set as the real one, generic ones included.</summary>
public static class ES3
{
    public static readonly Dictionary<string, Dictionary<string, object>> Files = new Dictionary<string, Dictionary<string, object>>();
    public static bool FileExists() { return false; }
    public static bool FileExists(string filePath) { return Files.ContainsKey(filePath); }
    public static bool KeyExists(string key, string filePath) { return Files.ContainsKey(filePath) && Files[filePath].ContainsKey(key); }
    public static object Load(string key) { throw new InvalidOperationException("wrong overload"); }
    public static T Load<T>(string key) { throw new InvalidOperationException("wrong overload"); }
    public static object Load(string key, object defaultValue) { throw new InvalidOperationException("wrong overload"); }
    public static object Load(string key, string filePath) { return Files[filePath][key]; }
    public static T Load<T>(string key, string filePath) { throw new InvalidOperationException("wrong overload"); }
    public static T Load<T>(string key, string filePath, T defaultValue) { return KeyExists(key, filePath) ? (T)Files[filePath][key] : defaultValue; }
    public static object Load(string key, string filePath, object defaultValue) { return KeyExists(key, filePath) ? Files[filePath][key] : defaultValue; }
    /// <summary>What the typed overload was called with last, to see which one the bridge picks.</summary>
    public static string LastTypedSave = "";
    public static void Save(string key, object value) { throw new InvalidOperationException("wrong overload"); }
    public static void Save<T>(string key, T value) { throw new InvalidOperationException("wrong overload"); }
    public static void Save(string key, object value, string filePath) { throw new InvalidOperationException("untyped save: the mod reads these keys with a type"); }
    public static void Save<T>(string key, T value, string filePath)
    {
        if (!Files.ContainsKey(filePath)) Files[filePath] = new Dictionary<string, object>();
        Files[filePath][key] = value;
        LastTypedSave = key + ":" + typeof(T).Name;
    }
}

public class GameNetworkManager
{
    public static GameNetworkManager Instance { get; private set; }
    public string currentSaveFileName = "LCSaveFile1";
    public static void Spawn() { Instance = new GameNetworkManager(); }
}

public class StartOfRound : APLC.NetworkBehaviourStandIn
{
    public static StartOfRound Instance { get; private set; }
    public static void Spawn() { Instance = new StartOfRound(); }
}

namespace RepoAP
{
    public class ArchipelagoConnection
    {
        public bool Online;
        public string Called;
        public bool connected { get { return Online; } }
        public object TryConnect(string address, int port, string pass, string player) { Called = address + ":" + port + "/" + pass + "/" + player; return new object(); }
    }
    public class Plugin
    {
        public static ArchipelagoConnection connection;
        public static string apAddress, apPort, apPassword, apSlot;
    }
    public static class MenuBuilder
    {
        public static int Popups;
        public static void BuildConnectingPopUp() { Popups++; }
    }
}

static partial class Program
{
    static int failures;

    static void Check(bool ok, string what)
    {
        Console.WriteLine((ok ? "ok    " : "FAIL  ") + what);
        if (!ok) failures++;
    }

    static void Section(string title)
    {
        Console.WriteLine();
        Console.WriteLine("== " + title);
    }

    static List<string> Strings(object o)
    {
        var list = new List<string>();
        if (o is object[] a) foreach (var x in a) list.Add((string)x);
        else if (o is System.Collections.ArrayList al) foreach (var x in al) list.Add((string)x);
        return list;
    }

    static bool All(Script s, List<string> conditions)
    {
        foreach (var c in conditions) { string p; if (!s.Check(c, out p)) return false; }
        return true;
    }

    static int Main(string[] args)
    {
        var file = args.Length > 0 ? args[0] : Path.Combine(AppDomain.CurrentDomain.BaseDirectory, @"..\..\..\..\..\crates\core\src\archipelago\recipes.json");
        var root = (Dictionary<string, object>)new JavaScriptSerializer().DeserializeObject(File.ReadAllText(file));
        var bridges = new Dictionary<string, Dictionary<string, object>>();
        foreach (Dictionary<string, object> r in (object[])root["recipes"])
            if (r.ContainsKey("bridge") && r["bridge"] != null) bridges[(string)r["game"]] = (Dictionary<string, object>)r["bridge"];

        Section("recipes, through the script interpreter");
        Recipes(bridges);
        Language();
        PluginChecks(bridges);
        UnityCheck();

        Console.WriteLine();
        Console.WriteLine(failures == 0 ? "all bridge checks passed" : failures + " bridge check(s) FAILED");
        return failures == 0 ? 0 : 1;
    }

    static void Recipes(Dictionary<string, Dictionary<string, object>> bridges)
    {
        var values = new Dictionary<string, string> { { "host", "my.host" }, { "port", "38281" }, { "slot", "Player, \"One\"" }, { "password", "p w=1" } };

        // ---- Lethal Company
        {
            var b = bridges["LethalCompany"];
            var s = new Script(values);
            var (wait, guard, steps) = (Strings(b["wait"]), Strings(b["guard"]), Strings(b["steps"]));
            Check(!All(s, wait), "LC: waits until the mod's network object exists");
            APLC.APLCNetworking.Spawn();
            Check(All(s, wait), "LC: wait satisfied once it exists");
            Check(!All(s, guard), "LC: guard fails before the lobby exists");
            StartOfRound.Spawn();
            APLC.NetworkBehaviourStandIn.Host = false;
            Check(!All(s, guard), "LC: guard fails for a joining player");
            APLC.NetworkBehaviourStandIn.Host = true;
            APLC.MultiworldHandler.Instance = new APLC.MultiworldHandler();
            Check(!All(s, guard), "LC: guard fails when the save already connected");
            APLC.MultiworldHandler.Instance = null;
            GameNetworkManager.Spawn();
            Check(All(s, guard), "LC: guard passes for a host on a save slot that was never used");
            ES3.Files["LCSaveFile1"] = new Dictionary<string, object> { { "Stats_DaysSpent", 0 } };
            Check(All(s, guard), "LC: guard passes on a save without any played day");
            ES3.Files["LCSaveFile1"]["Stats_DaysSpent"] = 12;
            Check(!All(s, guard), "LC: guard fails on a normal save with progress (it must not become an Archipelago save)");
            ES3.Files["LCSaveFile1"]["ArchipelagoSlot"] = "Somebody Else";
            Check(!All(s, guard), "LC: guard fails on a save of another slot");
            ES3.Files["LCSaveFile1"]["ArchipelagoSlot"] = "Player, \"One\"";
            Check(All(s, guard), "LC: guard passes on a save of this slot (reconnect, for example after the port changed)");

            // an existing save of this slot that still points at the real server
            var (beforeGuard, before) = (Strings(b["before_guard"]), Strings(b["before"]));
            var save = ES3.Files["LCSaveFile1"];
            save["ArchipelagoURL"] = "archipelago.example.org"; save["ArchipelagoPort"] = 60275; save["ArchipelagoPassword"] = "old";
            Check(All(s, beforeGuard), "LC: a save of this slot with another address is to be pointed at Kastrel");
            foreach (var step in before) s.Run(step);
            Check((string)save["ArchipelagoURL"] == "my.host" && (int)save["ArchipelagoPort"] == 38281 && (string)save["ArchipelagoPassword"] == "p w=1", "LC: the save now holds the address Kastrel hands out");
            Check(ES3.LastTypedSave == "ArchipelagoPassword:String" && save["ArchipelagoPort"] is int, "LC: values are saved with the types the mod loads them as");
            Check(!All(s, beforeGuard), "LC: a save that already points there is left alone");
            save["ArchipelagoSlot"] = "Somebody Else"; save["ArchipelagoURL"] = "other";
            Check(!All(s, beforeGuard), "LC: a save of another slot is never touched");
            ES3.Files.Remove("LCSaveFile1");
            Check(!All(s, beforeGuard), "LC: a new save has nothing to rewrite");
            foreach (var step in steps) s.Run(step);
            var sent = APLC.APLCNetworking.Sent;
            Check(sent.HasValue && sent.Value.URL == "my.host" && sent.Value.Port == 38281 && sent.Value.Slot == "Player, \"One\"" && sent.Value.Password == "p w=1", "LC: connection sent with the right values");
            Check(APLC.MwState.Created.HasValue && APLC.MwState.Created.Value.Port == 38281, "LC: multiworld state created");
            Check(APLC.ChatHandler.Seen == "my.host:38281/Player, \"One\"/p w=1", "LC: chat handler knows the connection");
        }

        // ---- R.E.P.O.
        {
            var b = bridges["REPO"];
            var s = new Script(values);
            var (wait, guard, steps) = (Strings(b["wait"]), Strings(b["guard"]), Strings(b["steps"]));
            Check(!All(s, wait), "REPO: waits until the mod created its connection");
            RepoAP.Plugin.connection = new RepoAP.ArchipelagoConnection { Online = true };
            Check(All(s, wait), "REPO: wait satisfied");
            Check(!All(s, guard), "REPO: guard fails when already connected");
            RepoAP.Plugin.connection.Online = false;
            Check(All(s, guard), "REPO: guard passes when not connected");
            foreach (var step in steps) s.Run(step);
            Check(RepoAP.Plugin.connection.Called == "my.host:38281/p w=1/Player, \"One\"", "REPO: TryConnect called with the right values");
            Check(RepoAP.Plugin.apAddress == "my.host" && RepoAP.Plugin.apPort == "38281" && RepoAP.Plugin.apSlot == "Player, \"One\"" && RepoAP.Plugin.apPassword == "p w=1", "REPO: menu fields set");
            Check(RepoAP.MenuBuilder.Popups == 1, "REPO: connecting popup opened");
        }

        // ---- language details
        {
            var s = new Script(values);
            string problem;
            Check(!s.Check("istrue No.Such::Thing", out problem) && problem != null, "unknown type is a failed condition, not a crash");
            Check(s.Check("isnull RepoAP.Plugin::connection.Called.Length", out problem) == false, "member of a value is read");
            RepoAP.Plugin.connection = null;
            Check(s.Check("isnull RepoAP.Plugin::connection.Called", out problem), "null on the way gives null");
            var threw = false;
            try { s.Run("call RepoAP.Plugin::connection.TryConnect($host, $port:int, $password, $slot)"); } catch (NullReferenceException) { threw = true; }
            Check(threw, "calling on null reports an error");
            threw = false;
            try { s.Run("delete everything"); } catch (ArgumentException) { threw = true; }
            Check(threw, "unknown steps are rejected");
        }
    }
}
