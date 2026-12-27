import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:grevidea/state/app_state.dart';
import 'auth_fixture.dart';
import 'package:grevidea/core/network/api_service.dart';

class DailyPlanApi extends AuthFixture {
  @override
  Future<dynamic> request(String path, {Map<String, dynamic>? data}) async {
    expect(path, '/api/v1/challenges');
    final item = {'id':'example', 'title':'Track your travel', 'description':'Sync a trip',
      'reward_points':10, 'difficulty':'easy', 'completed':true,
      'expires_at':DateTime.now().toUtc().add(const Duration(hours:2)).toIso8601String()};
    return [item, {...item, 'id':'recorded', 'proof_activity_id':'event'}, {}];
  }
}

class ReceiptApi extends AuthFixture {
  ApiResult reply = const ApiResult(400, null);
  int points = 0;
  String? requestedPath;
  @override
  Future<ApiResult> requestDetailed(String path,
      {Map<String, dynamic>? data, String method = 'POST'}) async {
    requestedPath = path;
    return reply;
  }

  @override
  Future<dynamic> request(String path, {Map<String, dynamic>? data}) async =>
      path == '/api/v1/points' ? {'total_points': points} : null;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => SharedPreferences.setMockInitialValues({}));
  test('Gateway mission fields display correctly and completed rows need evidence', () async {
    final missions = await DailyPlanApi().getDailyChallenges();
    expect(missions, hasLength(2));
    expect(missions.first['difficulty'], 'Easy');
    expect(missions.first['points'], 10);
    expect(missions.first['days_left'], 1);
    expect(missions.first['completed'], false);
    expect(missions.last['completed'], true);
  });

  test('Wrong credentials cannot unlock a cached profile', () async {
    final state = AppState(api: AuthFixture());
    addTearDown(state.dispose);
    expect(await state.signup(name:'Tester',email:'local@example.test',password:'Anything123'), isTrue);
    state.completeOnboarding();
    state.logout();
    expect(await state.login('local@example.test','Different123'), isFalse);
    expect(state.isAuthenticated, isFalse);
    expect(await state.login('local@example.test','Anything123'), isTrue);
    expect(state.hasCompletedOnboarding, isTrue);
    final prefs = await SharedPreferences.getInstance();
    expect(prefs.getString('grevidea_users_db'), isNot(contains('Anything123')));
    state.logout();
  });

  test('Claims require a matching receipt and refresh the ledger without double credit', () async {
    final api = ReceiptApi();
    final state = AppState(api: api);
    addTearDown(state.dispose);
    await state.signup(name: 'Test', email: 'test@example.test', password: 'TestAccount1');
    final mission = <String,dynamic>{'id':'mission', 'points':100000, 'completed':false};
    await state.verifyMission(mission);
    expect(api.requestedPath, '/api/v1/challenges/mission/complete');
    expect(mission['completed'], false);
    for (final bad in [
      {'mission_id':'other','proof_activity_id':'receipt'},
      {'mission_id':'mission','proof_activity_id':''},
    ]) {
      api.reply = ApiResult(200, {...bad, 'completed':true,'points_earned':10});
      await state.verifyMission(mission);
      expect(mission['completed'], false);
      expect(state.greenPoints, 0);
    }
    api.points = 60;
    for (final amount in [10, 0]) {
      api.reply = ApiResult(200, {'mission_id':'mission','completed':true,
        'proof_activity_id':'receipt','points_earned':amount});
      await state.verifyMission(mission);
      expect(mission['completed'], true);
      expect(mission['proof_activity_id'], 'receipt');
      expect(state.greenPoints, 60);
    }
    state.logout();
  });
}
