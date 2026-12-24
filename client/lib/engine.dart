import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;
import 'package:ffi/ffi.dart';

class Engine {
  late final _lib = DynamicLibrary.open(
      '${File(Platform.resolvedExecutable).parent.path}\\pictrelmesh_core.dll');
  late final _start = _lib.lookupFunction<
      Void Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>),
      void Function(Pointer<Utf8>, Pointer<Utf8>, Pointer<Utf8>)>('mesh_start');
  late final decide = _lib
      .lookupFunction<Void Function(Int32), void Function(int)>('mesh_decide');
  late final stop =
      _lib.lookupFunction<Void Function(), void Function()>('mesh_stop');
  late final _poll = _lib.lookupFunction<
      UintPtr Function(Pointer<Uint8>, UintPtr, Int32),
      int Function(Pointer<Uint8>, int, int)>('mesh_poll');
  static const capacity = 1920 * 1080 * 4 + 8;
  final _buf = calloc<Uint8>(capacity);

  void start(String host, String key, String id) => using((arena) {
        _start(
            host.toNativeUtf8(allocator: arena),
            key.toNativeUtf8(allocator: arena),
            id.toNativeUtf8(allocator: arena));
      });
  String status() => utf8.decode(_buf.asTypedList(_poll(_buf, 4096, 0)));

  Future<ui.Image?> frame() async {
    final size = _poll(_buf, capacity, 1);
    if (size < 8) return null;
    final header = ByteData.sublistView(_buf.asTypedList(8));
    final width = header.getUint32(0, Endian.little);
    final height = header.getUint32(4, Endian.little);
    if (width * height * 4 + 8 != size) return null;
    final buffer = await ui.ImmutableBuffer.fromUint8List(
        (_buf + 8).asTypedList(size - 8));
    final desc = ui.ImageDescriptor.raw(buffer,
        width: width, height: height, pixelFormat: ui.PixelFormat.rgba8888);
    try {
      final codec = await desc.instantiateCodec();
      try {
        return (await codec.getNextFrame()).image;
      } finally {
        codec.dispose();
      }
    } finally {
      desc.dispose();
      buffer.dispose();
    }
  }

  void dispose() {
    calloc.free(_buf);
  }
}
