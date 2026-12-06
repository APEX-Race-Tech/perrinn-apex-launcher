using System;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEditor.Build.Reporting;
using UnityEngine;

namespace Perrinn424.Launcher.Editor
{
    /// <summary>
    /// Batch-mode Windows player build used by the PERRINN APEX Launcher (APEX Race Tech).
    ///
    /// Unity.exe -batchmode -quit -nographics -forgetProjectPath -projectPath &lt;project&gt;
    ///   -buildTarget StandaloneWindows64
    ///   -executeMethod Perrinn424.Launcher.Editor.LauncherBuild.BuildWindows
    ///   -launcherScene "Assets/Scenes/424 Nordschleife Scene.unity"
    ///   -launcherOutput "C:\...\Builds\nordschleife" -logFile build.log
    ///
    /// Builds exactly one scene (as scene 0) so the player starts on the chosen circuit.
    /// Project settings, Build Settings and scenes are not modified.
    /// </summary>
    public static class LauncherBuild
    {
        public const string ResultTag = "PERRINN_LAUNCHER_BUILD_RESULT";

        public static void BuildWindows()
        {
            int exitCode = 1;
            try
            {
                exitCode = Run(Environment.GetCommandLineArgs()) ? 0 : 1;
            }
            catch (Exception e)
            {
                Debug.LogError(ResultTag + ": Failed: " + e.Message);
            }
            EditorApplication.Exit(exitCode);
        }

        static bool Run(string[] args)
        {
            string scene = Value(args, "-launcherScene");
            string output = Value(args, "-launcherOutput");
            if (string.IsNullOrEmpty(scene) || string.IsNullOrEmpty(output))
                throw new ArgumentException("-launcherScene and -launcherOutput are required.");

            scene = scene.Replace(Path.DirectorySeparatorChar, '/');
            if (!scene.StartsWith("Assets/", StringComparison.Ordinal) || !scene.EndsWith(".unity", StringComparison.Ordinal)
                || scene.Contains("..") || AssetDatabase.LoadAssetAtPath<SceneAsset>(scene) == null)
                throw new ArgumentException("Scene not found in this project: " + scene);
            if (!Path.IsPathRooted(output))
                throw new ArgumentException("-launcherOutput must be an absolute folder path.");

            Directory.CreateDirectory(output);
            string exe = Path.Combine(output, PlayerSettings.productName + ".exe");
            Debug.Log(ResultTag + ": Building " + scene + " to " + exe);

            BuildReport report = BuildPipeline.BuildPlayer(new BuildPlayerOptions
            {
                scenes = new[] { scene },
                locationPathName = exe,
                target = BuildTarget.StandaloneWindows64,
                targetGroup = BuildTargetGroup.Standalone,
                options = BuildOptions.None,
            });

            BuildSummary summary = report.summary;
            int errors = report.steps.Sum(step => step.messages.Count(m => m.type == LogType.Error || m.type == LogType.Exception));
            Debug.Log(string.Format("{0}: {1}; errors {2}; size {3} bytes; time {4:0}s; exe {5}",
                ResultTag, summary.result, errors, summary.totalSize, summary.totalTime.TotalSeconds, exe));
            return summary.result == BuildResult.Succeeded;
        }

        static string Value(string[] args, string name)
        {
            int index = Array.IndexOf(args, name);
            return index >= 0 && index + 1 < args.Length ? args[index + 1] : null;
        }
    }
}
