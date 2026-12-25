import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'package:ffi/ffi.dart';

class Engine {
  late final _lib = DynamicLibrary.open(
      '${File(Platform.resolvedExecutable).parent.path}\\pictrelmesh_core.dll');
  late final _start = _lib.lookupFunction<
      Void Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>),
      void Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>)>('mesh_start');
  late final _addNode = _lib.lookupFunction<
      Void Function(Int32, Pointer<Utf8>, Pointer<Utf8>, Int32),
      void Function(int, Pointer<Utf8>, Pointer<Utf8>, int)>('mesh_add_node');
  void addNode(int index, String address, String key, bool initial) =>
      using((arena) {
        _addNode(index, address.toNativeUtf8(allocator: arena),
            key.toNativeUtf8(allocator: arena), initial ? 1 : 0);
      });
  late final switchNode =
      _lib.lookupFunction<Int32 Function(Int32), int Function(int)>(
          'mesh_switch_node');
  String nodeStatus() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 3)));
  String remoteLayout() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 4)));
  late final viewScreen =
      _lib.lookupFunction<Int32 Function(Int32), int Function(int)>(
          'mesh_view_screen');
  late final _selectDisplay = _lib.lookupFunction<
      Int32 Function(Pointer<Utf8>, UintPtr),
      int Function(Pointer<Utf8>, int)>('mesh_select_display');
  bool selectDisplay(String layout, int handle) => using((arena) =>
      _selectDisplay(layout.toNativeUtf8(allocator: arena), handle) == 1);
  String viewers() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 5)));
  late final viewerAction = _lib.lookupFunction<Void Function(Uint32, Int32),
      void Function(int, int)>('mesh_viewer_action');
  late final shareSettings = _lib.lookupFunction<
      Int32 Function(Int32, Int32, Int32, Int32, Int32),
      int Function(int, int, int, int, int)>('mesh_share_options');
  late final adapters =
      _lib.lookupFunction<Void Function(Int32, Int32), void Function(int, int)>(
          'mesh_adapters');
  late final preferences = _lib.lookupFunction<
      Void Function(Int32, Int32, Int32),
      void Function(int, int, int)>('mesh_preferences');
  late final pause =
      _lib.lookupFunction<Void Function(), void Function()>('mesh_pause');
  late final stop =
      _lib.lookupFunction<Void Function(), void Function()>('mesh_stop');
  late final _poll = _lib.lookupFunction<
      UintPtr Function(Pointer<Uint8>, UintPtr, Int32),
      int Function(Pointer<Uint8>, int, int)>('mesh_poll');
  final _buf = calloc<Uint8>(4096);

  void start(String host, String key, String id) => using((arena) {
        _start(
            host.toNativeUtf8(allocator: arena),
            key.toNativeUtf8(allocator: arena),
            id.toNativeUtf8(allocator: arena));
      });
  String status() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 0)));
  String stats() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 2)));
  void dispose() => calloc.free(_buf);
}
