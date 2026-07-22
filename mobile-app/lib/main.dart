import 'package:flutter/material.dart';
import 'package:permission_handler/permission_handler.dart';

import 'screens/connect_screen.dart';
import 'screens/measure_screen.dart';
import 'services/audio_service.dart';
import 'services/webrtc_service.dart';

void main() {
  runApp(const TuningExpertApp());
}

class TuningExpertApp extends StatelessWidget {
  const TuningExpertApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: '调音专家',
      theme: ThemeData(
        colorScheme: ColorScheme.fromSeed(
          seedColor: const Color(0xFF0066CC),
          brightness: Brightness.light,
        ),
        scaffoldBackgroundColor: const Color(0xFFF5F5F7),
        useMaterial3: true,
      ),
      home: const HomeScreen(),
    );
  }
}

class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

class _HomeScreenState extends State<HomeScreen> {
  final AudioService _audio = AudioService();
  final WebRtcService _peer = WebRtcService();
  bool _connected = false;
  String? _error;

  Future<void> _connect(String pairingCode) async {
    setState(() => _error = null);
    try {
      final status = await Permission.microphone.request();
      if (!status.isGranted) throw StateError('需要麦克风权限');
      await _peer.connect(pairingCode.trim());
      if (!mounted) return;
      setState(() => _connected = true);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('调音专家')),
      body: _connected
          ? MeasureScreen(peer: _peer, audioService: _audio)
          : ConnectScreen(onConnect: _connect, error: _error),
    );
  }

  @override
  void dispose() {
    _peer.dispose();
    _audio.dispose();
    super.dispose();
  }
}
