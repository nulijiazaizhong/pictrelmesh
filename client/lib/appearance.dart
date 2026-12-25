import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

const window = MethodChannel('pictrelmesh/window');
const monoFont = 'Cascadia Mono';
const monoFallback = ['Consolas', 'Microsoft YaHei UI'];
const headingStyle =
    TextStyle(fontSize: 18, height: 1.45, fontWeight: FontWeight.w700);
const numberStyle = TextStyle(
    fontFamily: monoFont,
    fontFamilyFallback: monoFallback,
    fontSize: 40,
    height: 1.1,
    fontWeight: FontWeight.w700,
    letterSpacing: 1.6,
    fontFeatures: [FontFeature.tabularFigures()]);

extension MeshColors on ColorScheme {
  bool get dark => brightness == Brightness.dark;
  Color get tertiaryText =>
      dark ? const Color(0xff788883) : const Color(0xff5f716c);
  Color get warning => dark ? const Color(0xffffd38f) : const Color(0xff8a5a00);
  Color get warningSurface =>
      dark ? const Color(0xff3a2a0c) : const Color(0xffffe9c4);
  Color get hover => dark ? const Color(0xff7be8c6) : const Color(0xff00594a);
  Color get pressed => dark ? const Color(0xff48c9a2) : const Color(0xff00473b);
  Color latency(int ms) => ms < 0 || ms == 65535
      ? onSurfaceVariant
      : ms < 80
          ? primary
          : ms <= 180
              ? warning
              : error;
  Color get selection => Color.alphaBlend(primary.withOpacity(.06), surface);
}

ThemeData clientTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  Color token(int day, int night) => Color(dark ? night : day);
  final surface = token(0xffffffff, 0xff0b0d0d);
  final accent = token(0xff006b59, 0xff5fe0b7);
  final colors = ColorScheme.fromSeed(seedColor: accent, brightness: brightness)
      .copyWith(
          primary: accent,
          onPrimary: token(0xffffffff, 0xff00261d),
          surfaceTint: Colors.transparent,
          surface: surface,
          surfaceContainerLow: surface,
          surfaceContainerHigh: surface,
          surfaceContainerLowest: token(0xfff3f6f5, 0xff000000),
          surfaceContainer: token(0xfff7faf9, 0xff0f1211),
          surfaceContainerHighest: token(0xffebf1ef, 0xff161a19),
          secondaryContainer: token(0xffd5f2e9, 0xff123a30),
          onSecondaryContainer: token(0xff003a2f, 0xffb6f3de),
          onSurface: token(0xff0f2925, 0xfff2f7f5),
          onSurfaceVariant: token(0xff4c615c, 0xffa9b8b3),
          outlineVariant: token(0xffd6e0dc, 0xff262c2a),
          outline: token(0xffb3c2bc, 0xff3d4643),
          error: token(0xffb42e33, 0xffff8f8a),
          errorContainer: token(0xfffbe4e3, 0xff3a1513),
          onError: token(0xffffffff, 0xff3a0907),
          scrim: token(0x6b0f2925, 0xa8000000));
  final shape = RoundedRectangleBorder(borderRadius: BorderRadius.circular(10));
  const buttonText = TextStyle(
      fontFamily: 'Microsoft YaHei UI',
      fontSize: 15,
      fontWeight: FontWeight.w600);
  const size = Size(0, 44);
  final focusSide = WidgetStateProperty.resolveWith<BorderSide?>((states) =>
      states.contains(WidgetState.focused)
          ? BorderSide(color: accent, width: 2)
          : null);
  final border = OutlineInputBorder(
      borderSide: BorderSide(color: colors.outline),
      borderRadius: BorderRadius.circular(10));
  return ThemeData(
    useMaterial3: true,
    fontFamily: 'Microsoft YaHei UI',
    colorScheme: colors,
    visualDensity: VisualDensity.standard,
    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
    scaffoldBackgroundColor: colors.surfaceContainerLowest,
    textTheme: const TextTheme(
        bodyMedium: TextStyle(
            fontSize: 15,
            height: 1.47,
            fontFeatures: [FontFeature.tabularFigures()])),
    dialogTheme: DialogTheme(
        backgroundColor: surface,
        shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(20),
            side: BorderSide(color: colors.outlineVariant)),
        titleTextStyle: headingStyle.copyWith(color: colors.onSurface)),
    snackBarTheme:
        SnackBarThemeData(behavior: SnackBarBehavior.floating, shape: shape),
    dividerTheme:
        DividerThemeData(color: colors.outlineVariant, thickness: 1, space: 1),
    iconButtonTheme: IconButtonThemeData(
        style: IconButton.styleFrom(
                iconSize: 20,
                minimumSize: const Size.square(36),
                padding: const EdgeInsets.all(7),
                shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(6)),
                foregroundColor: colors.onSurfaceVariant)
            .copyWith(
                side: WidgetStateProperty.resolveWith((states) =>
                    focusSide.resolve(states) ??
                    BorderSide(color: colors.outline)))),
    popupMenuTheme: PopupMenuThemeData(
        elevation: 4,
        shape: shape.copyWith(side: BorderSide(color: colors.outlineVariant)),
        color: surface),
    outlinedButtonTheme: OutlinedButtonThemeData(
        style: OutlinedButton.styleFrom(
                textStyle: buttonText,
                minimumSize: size,
                shape: shape,
                backgroundColor: surface,
                foregroundColor: colors.onSurface,
                padding: const EdgeInsets.symmetric(horizontal: 16))
            .copyWith(
                side: WidgetStateProperty.resolveWith((states) =>
                    focusSide.resolve(states) ??
                    BorderSide(
                        color: states.contains(WidgetState.hovered)
                            ? accent
                            : colors.outline)))),
    textButtonTheme: TextButtonThemeData(
        style:
            TextButton.styleFrom(minimumSize: const Size(0, 36), shape: shape)
                .copyWith(side: focusSide)),
    filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
                textStyle: buttonText,
                minimumSize: size,
                shape: shape,
                padding: const EdgeInsets.symmetric(horizontal: 16),
                disabledBackgroundColor: accent.withOpacity(.5),
                disabledForegroundColor: colors.onPrimary)
            .copyWith(
                backgroundColor: WidgetStateProperty.resolveWith((states) {
                  if (states.contains(WidgetState.disabled)) {
                    return accent.withOpacity(.5);
                  }
                  if (states.contains(WidgetState.pressed)) {
                    return colors.pressed;
                  }
                  if (states.contains(WidgetState.hovered)) return colors.hover;
                  return accent;
                }),
                side: WidgetStateProperty.resolveWith((states) =>
                    states.contains(WidgetState.focused)
                        ? BorderSide(color: colors.onSurface, width: 2)
                        : null))),
    inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: surface,
        isDense: true,
        contentPadding:
            const EdgeInsets.symmetric(horizontal: 16, vertical: 11),
        prefixIconColor: colors.onSurfaceVariant,
        hintStyle: TextStyle(color: colors.tertiaryText),
        enabledBorder: border,
        border: border,
        focusedBorder:
            border.copyWith(borderSide: BorderSide(color: accent, width: 2)),
        errorMaxLines: 3),
  );
}

ButtonStyle smallButton({Color? foreground, Color? background}) =>
    TextButton.styleFrom(
        minimumSize: const Size(0, 36),
        padding: const EdgeInsets.symmetric(horizontal: 12),
        textStyle: const TextStyle(
            fontFamily: 'Microsoft YaHei UI',
            fontSize: 13,
            fontWeight: FontWeight.w600),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
        foregroundColor: foreground,
        backgroundColor: background);

class StatusChip extends StatelessWidget {
  const StatusChip(this.label,
      {super.key, this.active = false, this.warning = false, this.dot = false});
  final String label;
  final bool active, warning, dot;
  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    final ink = warning
        ? c.warning
        : active
            ? c.onSecondaryContainer
            : c.onSurfaceVariant;
    return Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 3),
        decoration: BoxDecoration(
            color: warning
                ? c.warningSurface
                : active
                    ? c.secondaryContainer
                    : c.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(99)),
        child: Row(mainAxisSize: MainAxisSize.min, children: [
          if (dot) ...[
            Icon(warning ? Icons.pause : Icons.circle,
                size: warning ? 14 : 7, color: ink),
            const SizedBox(width: 6)
          ],
          Text(label,
              style: TextStyle(
                  color: ink,
                  fontSize: 12,
                  height: 1.5,
                  fontWeight: FontWeight.w600))
        ]));
  }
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
