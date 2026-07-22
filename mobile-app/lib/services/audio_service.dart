import 'dart:typed_data';
import 'package:record/record.dart';

typedef AudioCallback = void Function(Float64List samples);

class AudioService {
  final AudioRecorder _recorder = AudioRecorder();
  bool _isRecording = false;

  Future<bool> hasPermission() async {
    return await _recorder.hasPermission();
  }

  Future<void> startRecording(AudioCallback onAudio) async {
    if (_isRecording) return;

    final stream = await _recorder.startStream(const RecordConfig(
      encoder: AudioEncoder.pcm16bits,
      sampleRate: 48000,
      numChannels: 1,
      echoCancel: false,
      noiseSuppress: false,
      autoGain: false,
    ));
    _isRecording = true;

    stream.listen((data) {
      final samples = _pcm16ToFloat32(data);
      onAudio(samples);
    });
  }

  Float64List _pcm16ToFloat32(Uint8List bytes) {
    final pcm16 = Int16List.view(
      bytes.buffer,
      bytes.offsetInBytes,
      bytes.lengthInBytes ~/ 2,
    );
    final float32 = Float64List(pcm16.length);
    for (int i = 0; i < pcm16.length; i++) {
      float32[i] = pcm16[i] / 32768.0;
    }
    return float32;
  }

  Future<void> stopRecording() async {
    if (!_isRecording) return;
    await _recorder.stop();
    _isRecording = false;
  }

  void dispose() {
    _recorder.dispose();
  }
}
