using System;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using static StoneNote.Native;

namespace StoneNote;

// Only detached paths cross to file workers. A separate lease survives
// atomic replacement of either journal, even after another window adopts it.
internal static class RecoveryFiles
{
    internal static FileStream LockInstance(string root, string owner) =>
        new(Path.Combine(root, owner + ".lock"), FileMode.OpenOrCreate,
            FileAccess.ReadWrite, FileShare.None, 1, FileOptions.DeleteOnClose);

    internal static bool IsLog(string name) =>
        name.Length == 38 && name[32] == '-' && name[33] is '0' or '1'
        && name.EndsWith(".snr", StringComparison.Ordinal)
        && Guid.TryParseExact(name[..32], "N", out _);

    private static void Cleanup(string path, bool retire)
    {
        var error = new ushort[2048];
        if (sn_log_cleanup(path, (nuint)path.Length, retire ? 1 : 0, error) < 0)
            throw new IOException(OutputText(error));
    }

    internal static Task DeleteLog(string path) => Task.Run(() => Cleanup(path, true));

    internal static FileInfo[] Scan(string root, string current)
    {
        var directory = new DirectoryInfo(root);
        foreach (var sidecar in directory.EnumerateDirectories("*.snr.assets"))
        {
            var log = Path.GetFileNameWithoutExtension(sidecar.Name);
            if (!IsLog(log) || log[..32] == current) continue;
            try
            {
                using var held = LockInstance(root, log[..32]);
                // Recheck existence only after the other instance has released its lease.
                Cleanup(Path.Combine(root, log), false);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                // Busy or inaccessible. Still offer recovery of other documents.
                System.Diagnostics.Debug.WriteLine(e.Message);
            }
        }
        return directory.GetFiles("*.snr").Where(f => IsLog(f.Name) && f.Name[..32] != current)
            .OrderByDescending(f => f.LastWriteTimeUtc).ToArray();
    }
}
