using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows.Forms;

[assembly: AssemblyTitle("PictrelMesh Setup")]
[assembly: AssemblyProduct("PictrelMesh")]

internal static class Setup
{
    [STAThread]
    static int Main(string[] args)
    {
        bool silent = false;
        string target = null;
        for (int i = 0; i < args.Length; i++)
        {
            switch (args[i].ToLowerInvariant())
            {
                case "/s":
                case "--silent":
                    silent = true;
                    break;
                case "--installto":
                    if (++i == args.Length || string.IsNullOrWhiteSpace(args[i]) || args[i].Contains("\""))
                        return 87;
                    target = args[i];
                    break;
                default:
                    return 87;
            }
        }

        string temp = Path.Combine(Path.GetTempPath(), "PictrelMesh-" + Guid.NewGuid().ToString("N"));
        string msi = Path.Combine(temp, "PictrelMesh.msi");
        try
        {
            Directory.CreateDirectory(temp);
            using (var input = Assembly.GetExecutingAssembly().GetManifestResourceStream("PictrelMesh.msi"))
            using (var output = File.Open(msi, FileMode.CreateNew, FileAccess.Write))
                input.CopyTo(output);

            string options = "/i \"" + msi + "\" /norestart";
            if (silent) options += " /qn";
            if (target != null) options += " VELOPACK_INSTALLDIR=\"" + Path.GetFullPath(target) + "\"";
            var start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "msiexec.exe"), options);
            start.UseShellExecute = false;
            using (var process = Process.Start(start))
            {
                process.WaitForExit();
                return process.ExitCode;
            }
        }
        catch (Exception error)
        {
            if (!silent) MessageBox.Show(error.Message, "PictrelMesh Setup", MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1603;
        }
        finally
        {
            if (Directory.Exists(temp))
            {
                File.Delete(msi);
                Directory.Delete(temp);
            }
        }
    }
}
