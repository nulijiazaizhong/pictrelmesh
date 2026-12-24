import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

const window = MethodChannel('pictrelmesh/window');
const _green = Color(0xff006b59);

ThemeData clientTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  final colors =
      ColorScheme.fromSeed(seedColor: _green, brightness: brightness).copyWith(
    primary: dark ? const Color(0xff82e3c5) : _green,
    onPrimary: dark ? const Color(0xff00382e) : Colors.white,
    surface: dark ? const Color(0xff182522) : Colors.white,
    onSurface: dark ? const Color(0xffe6f1ed) : const Color(0xff142e2b),
    onSurfaceVariant: dark ? const Color(0xffb4c9c2) : const Color(0xff526765),
    error: dark ? const Color(0xffffb4ab) : const Color(0xffb02d35),
  );
  return ThemeData(
    useMaterial3: true,
    fontFamily: 'Microsoft YaHei UI',
    colorScheme: colors,
    scaffoldBackgroundColor:
        dark ? const Color(0xff0e1715) : const Color(0xfff7faf9),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        minimumSize: const Size(128, 48),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      ),
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: colors.surface,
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
