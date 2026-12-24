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
  late final decide = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('mesh_decide');
  late final preferences = _lib.lookupFunction<
      Void Function(Int32, Int32, Int32),
      void Function(int, int, int)>('mesh_preferences');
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
