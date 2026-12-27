import 'package:flutter_test/flutter_test.dart';
import 'package:grevidea/core/network/api_service.dart';

class ResearchApi extends ApiService {
  ResearchApi(this.result) : super.forTesting();
  final ApiResult result;
  Map<String, dynamic>? sent;

  @override
  Future<ApiResult> requestDetailed(String path,
      {Map<String, dynamic>? data, String method = 'POST'}) async {
    expect(path, '/api/v1/ai/chat');
    sent = data;
    return result;
  }
}

void main() {
  test('preserves lookup choices and only shows distinct secure source URLs', () async {
    final api = ResearchApi(const ApiResult(200, {
      'response': 'Urban trees provide shade.',
      'tools_used': ['openalex_search'],
      'sources': [
        'https://doi.org/example',
        'javascript:alert(1)',
        'https://doi.org/example',
        'https://account@invalid.example',
        'http://invalid.example',
      ],
    }));
    final answer = await api.climateAnswer('  Urban trees  ', web: true, papers: true);
    expect(api.sent, {'message': 'Urban trees', 'web_search': true, 'paper_search': true});
    expect(answer.sources.single.toString(), 'https://doi.org/example');
    expect(answer.missing, ['Web']);
  });

  test('plain questions can opt out of both searches', () async {
    final api = ResearchApi(const ApiResult(401, null));
    final answer = await api.climateAnswer('My commute', web: false, papers: false);
    expect(api.sent, {'message': 'My commute', 'web_search': false, 'paper_search': false});
    expect(answer.text, contains('sign in'));
    expect(answer.sources, isEmpty);
  });
}
