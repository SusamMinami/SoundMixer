import 'package:flutter/material.dart';
import 'package:permission_handler/permission_handler.dart';
import 'package:web_socket_channel/web_socket_channel.dart';
import 'screens/connect_screen.dart';
import 'screens/measure_screen.dart';
import 'services/mdns_service.dart';
import 'services/audio_service.dart';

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
        brightness: Brightness.dark,
        primarySwatch: Colors.deepPurple,
        scaffoldBackgroundColor: const Color(0xFF1A1A2E),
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
  final MdnsService _mdns = MdnsService();
  final AudioService _audio = AudioService();
  WebSocketChannel? _channel;
  bool _connected = false;
  String? _serverAddress;

  @override
  void initState() {
    super.initState();
    _discoverServer();
  }

  Future<void> _discoverServer() async {
    _serverAddress = await _mdns.findServer();
    if (_serverAddress != null) {
      _connect();
    }
  }

  Future<void> _connect() async {
    if (_serverAddress == null) return;
    
    final status = await Permission.microphone.request();
    if (!status.isGranted) return;

    _channel = WebSocketChannel.connect(
      Uri.parse('ws://$_serverAddress:8765/ws'),
    );
    
    setState(() => _connected = true);
    
    _channel!.stream.listen((message) {
      // 处理来自电脑的消息
    });

    _channel!.sink.add('{"type":"phone_ready","sample_rate":48000}');
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: const Text('🎵 调音专家'),
        centerTitle: true,
      ),
      body: _connected 
        ? MeasureScreen(channel: _channel!, audioService: _audio)
        : const ConnectScreen(),
    );
  }

  @override
  void dispose() {
    _channel?.sink.close();
    _audio.dispose();
    super.dispose();
  }
}
