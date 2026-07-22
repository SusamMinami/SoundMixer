import 'package:flutter/material.dart';

import '../services/audio_service.dart';
import '../services/webrtc_service.dart';

class MeasureScreen extends StatefulWidget {
  const MeasureScreen({
    super.key,
    required this.peer,
    required this.audioService,
  });

  final WebRtcService peer;
  final AudioService audioService;

  @override
  State<MeasureScreen> createState() => _MeasureScreenState();
}

class _MeasureScreenState extends State<MeasureScreen> {
  bool _recording = false;
  double _level = 0;
  String _point = '等待桌面端开始测量';

  @override
  void initState() {
    super.initState();
    widget.peer.onControl = _handleControl;
    _startMicrophone();
  }

  Future<void> _startMicrophone() async {
    await widget.audioService.startRecording((samples) {
      var squareSum = 0.0;
      for (final sample in samples) {
        squareSum += sample * sample;
      }
      if (_recording) widget.peer.sendAudio(samples, 48000);
      if (mounted) {
        setState(() => _level = (squareSum / samples.length).clamp(0, 1));
      }
    });
    widget.peer.notifyMicrophoneReady(48000);
  }

  void _handleControl(Map<String, dynamic> message) {
    switch (message['type']) {
      case 'start-measurement':
        setState(() => _recording = true);
        break;
      case 'stop-measurement':
        setState(() => _recording = false);
        widget.peer.notifyMeasurementStopped(
          (message['captureId'] as num?)?.toInt() ?? 0,
        );
        break;
      case 'measurement-point':
        setState(() {
          _point = '${message['name']} · ${message['point']}/${message['total']}';
        });
        break;
    }
  }

  @override
  Widget build(BuildContext context) {
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Padding(
          padding: const EdgeInsets.all(28),
          child: Card(
            child: Padding(
              padding: const EdgeInsets.all(24),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  CircleAvatar(
                    radius: 52,
                    backgroundColor: _recording
                        ? const Color(0xFFFFF4E5)
                        : const Color(0xFFEAF3FF),
                    child: Icon(
                      Icons.mic,
                      size: 48,
                      color: _recording
                          ? const Color(0xFFC93400)
                          : const Color(0xFF0066CC),
                    ),
                  ),
                  const SizedBox(height: 24),
                  Text(_point, style: Theme.of(context).textTheme.titleMedium),
                  const SizedBox(height: 22),
                  LinearProgressIndicator(value: _level * 8),
                  const SizedBox(height: 10),
                  const Text('麦克风朝上，与耳朵保持相同高度'),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  void dispose() {
    widget.audioService.stopRecording();
    super.dispose();
  }
}
