import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

const window = MethodChannel('pictrelmesh/window');
const _green = Color(0xff006b59);

ThemeData clientTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  final colors =
      ColorScheme.fromSeed(seedColor: _green, brightness: brightness).copyWith(
    primary: dark ? const Color(0xff9af2d0) : _green,
    onPrimary: dark ? Colors.black : Colors.white,
    surfaceTint: dark ? Colors.transparent : null,
    surfaceContainerLow: dark ? const Color(0xff080808) : null,
    surfaceContainerHigh: dark ? const Color(0xff101010) : null,
    surfaceContainerLowest: dark ? Colors.black : null,
    secondaryContainer: dark ? const Color(0xff202020) : null,
    onSecondaryContainer: dark ? Colors.white : null,
    outlineVariant: dark ? const Color(0xff343434) : null,
    surface: dark ? const Color(0xff000000) : Colors.white,
    surfaceContainer: dark ? const Color(0xff080808) : const Color(0xfff2f7f5),
    surfaceContainerHighest:
        dark ? const Color(0xff151515) : const Color(0xffe5eeeb),
    onSurface: dark ? const Color(0xfff5f5f5) : const Color(0xff142e2b),
    onSurfaceVariant: dark ? const Color(0xffbdbdbd) : const Color(0xff526765),
    outline: dark ? const Color(0xff686868) : const Color(0xff758d86),
    error: dark ? const Color(0xffffb4ab) : const Color(0xffb02d35),
  );
  return ThemeData(
    useMaterial3: true,
    fontFamily: 'Microsoft YaHei UI',
    colorScheme: colors,
    scaffoldBackgroundColor: dark ? Colors.black : const Color(0xfff7faf9),
    dialogTheme: DialogTheme(
        backgroundColor: dark ? const Color(0xff080808) : Colors.white),
    popupMenuTheme: PopupMenuThemeData(
        color: dark ? const Color(0xff101010) : Colors.white),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: const Size(128, 48),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: dark ? const Color(0xff080808) : colors.surface,
      border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
    ),
  );
}

ThemeMode readAppearance(File file) {
  try {
    if (file.existsSync()) {
      final name = file.readAsStringSync().trim();
      return ThemeMode.values.firstWhere((mode) => mode.name == name,
          orElse: () => ThemeMode.system);
    }
  } on FileSystemException {
    return ThemeMode.system;
  }
  return ThemeMode.system;
}

class AppearanceMenu extends StatelessWidget {
  const AppearanceMenu(
      {super.key, required this.mode, required this.onChanged});

  final ThemeMode mode;
  final ValueChanged<ThemeMode> onChanged;
  static const options = {
    ThemeMode.system: ('跟随系统', Icons.brightness_auto_outlined),
    ThemeMode.light: ('浅色模式', Icons.light_mode_outlined),
    ThemeMode.dark: ('深色模式', Icons.dark_mode_outlined),
  };

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return PopupMenuButton<ThemeMode>(
      tooltip: '切换主题',
      icon: Icon(options[mode]!.$2),
      onSelected: onChanged,
      itemBuilder: (context) => [
        for (final entry in options.entries)
          PopupMenuItem(
            value: entry.key,
            child: Semantics(
                selected: mode == entry.key,
                child: Row(children: [
                  Icon(entry.value.$2,
                      size: 19, color: colors.onSurfaceVariant),
                  const SizedBox(width: 12),
                  Text(entry.value.$1),
                  const SizedBox(width: 18),
                  if (mode == entry.key)
                    Icon(Icons.check, size: 18, color: colors.primary),
                ])),
          ),
      ],
    );
  }
}
