import 'dart:convert';
import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:web_socket_channel/web_socket_channel.dart';
import '../services/audio_service.dart';

class MeasureScreen extends StatefulWidget {
  final WebSocketChannel channel;
  final AudioService audioService;

  const MeasureScreen({
    super.key,
    required this.channel,
    required this.audioService,
  });

  @override
  State<MeasureScreen> createState() => _MeasureScreenState();
}

class _MeasureScreenState extends State<MeasureScreen> {
  bool _recording = false;
  double _micLevel = 0;
  int _currentPoint = 0;
  int _totalPoints = 5;
  String _currentPointName = '等待开始...';

  @override
  void initState() {
    super.initState();
    _listenToMessages();
  }

  void _listenToMessages() {
    widget.channel.stream.listen((rawMessage) {
      final message = jsonDecode(rawMessage);
      switch (message['type']) {
        case 'start_measurement':
          _startRecording(message['config']);
          break;
        case 'stop_measurement':
          _stopRecording();
          break;
        case 'measurement_point':
          setState(() {
            _currentPoint = message['point'];
            _totalPoints = message['total'];
            _currentPointName = message['name'];
          });
          break;
      }
    });
  }

  Future<void> _startRecording(Map<String, dynamic> config) async {
    setState(() => _recording = true);
    await widget.audioService.startRecording((samples) {
      final pcmData = samples.map((s) => (s * 32767).toInt()).toList();
      widget.channel.sink.add(jsonEncode({
        'type': 'audio_data',
        'timestamp': DateTime.now().millisecondsSinceEpoch,
        'sampleRate': 48000,
        'data': pcmData,
      }));
      
      double rms = 0;
      for (var s in samples) {
        rms += s * s;
      }
      rms = rms / samples.length;
      setState(() {
        _micLevel = (rms * 100).clamp(0, 100);
      });
    });
  }

  Future<void> _stopRecording() async {
    await widget.audioService.stopRecording();
    setState(() {
      _recording = false;
      _micLevel = 0;
    });
  }

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(24.0),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Container(
            width: 140,
            height: 140,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: _recording 
                ? Colors.orange.withOpacity(0.2)
                : Colors.green.withOpacity(0.2),
              border: Border.all(
                color: _recording ? Colors.orange : Colors.green,
                width: 3,
              ),
            ),
            child: Icon(
              _recording ? Icons.mic : Icons.mic_none,
              size: 70,
              color: _recording ? Colors.orange : Colors.green,
            ),
          ),
          const SizedBox(height: 32),
          if (_recording) ...[
            Text(
              '正在测量：$_currentPointName',
              style: const TextStyle(fontSize: 18, fontWeight: FontWeight.w600),
            ),
            const SizedBox(height: 8),
            Text('$_currentPoint / $_totalPoints',
              style: const TextStyle(color: Colors.white70),
            ),
          ] else ...[
            const Text(
              '已连接',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.w600, color: Colors.green),
            ),
            const SizedBox(height: 8),
            const Text(
              '麦克风已就绪，请在电脑端操作',
              style: TextStyle(color: Colors.white70),
            ),
          ],
          const SizedBox(height: 40),
          ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: LinearProgressIndicator(
              value: _micLevel / 100,
              minHeight: 16,
              backgroundColor: Colors.white10,
              valueColor: const AlwaysStoppedAnimation<Color>(Colors.green),
            ),
          ),
          const SizedBox(height: 16),
          const Text(
            '请将手机固定在听音位置，麦克风朝上',
            style: TextStyle(color: Colors.white54, fontSize: 13),
          ),
        ],
      ),
    );
  }

  @override
  void dispose() {
    widget.audioService.dispose();
    super.dispose();
  }
}
