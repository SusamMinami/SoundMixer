import 'package:multicast_dns/multicast_dns.dart';

class MdnsService {
  static const String _serviceType = '_tuning-expert._tcp';
  
  Future<String?> findServer({Duration timeout = const Duration(seconds: 5)}) async {
    final MDnsClient client = MDnsClient();
    String? address;
    
    try {
      await client.start();
      
      await for (final PtrResourceRecord ptr in client.lookup<PtrResourceRecord>(
        ResourceRecordQuery.serverPointer(_serviceType),
        timeout: timeout,
      )) {
        await for (final SrvResourceRecord srv in client.lookup<SrvResourceRecord>(
          ResourceRecordQuery.service(ptr.domainName),
          timeout: timeout,
        )) {
          await for (final IPAddressResourceRecord ip in client.lookup<IPAddressResourceRecord>(
            ResourceRecordQuery.addressIPv4(srv.target),
            timeout: timeout,
          )) {
            address = '${ip.address.host}:${srv.port}';
            break;
          }
          break;
        }
        break;
      }
    } catch (e) {
      print('mDNS lookup error: $e');
    } finally {
      client.stop();
    }
    
    return address;
  }
}
