"""Acceptance checks against a DISPOSABLE PostGIS database; never production.
Run the gateway with CI-created database, then execute this script.
"""
import concurrent.futures
import datetime
import json
import time
import urllib.error
import urllib.request
import uuid

BASE='http://127.0.0.1:3000'
def request(path, body=None, token=None):
    headers={'Content-Type':'application/json'}
    if token:headers['Authorization']='Bearer '+token
    data=None if body is None else json.dumps(body).encode()
    req=urllib.request.Request(BASE+path,data=data,headers=headers)
    try:
        with urllib.request.urlopen(req,timeout=10) as response:return response.status,json.load(response)
    except urllib.error.HTTPError as error:
        raw=error.read().decode()
        try:return error.code,json.loads(raw)
        except ValueError:return error.code,raw

def data(result):
    code,body=result
    assert code==200,(code,body)
    return body.get('data',body)

def run():
    for _ in range(30):
        try:
            status, health = request('/health')
            if status == 200 and health.get('brain_connected') and health.get('database_connected'):
                break
        except OSError:pass
        time.sleep(.5)
    else:
        raise RuntimeError('The disposable database and GCI must both be ready')
    suffix=uuid.uuid4().hex[:8]
    def signup(name):return data(request('/api/v1/auth/register',{'email':f'{name}-{suffix}@example.test','password':'disposable-password-2026','display_name':name}))['token']
    driver=signup('Driver'); rider=signup('Rider'); other=signup('Other')
    assert request('/internal/tools/carbon_calculator',{'mode':'walk','distance_km':2})[0]==401
    calc=data(request('/api/v1/carbon/calculate',{'mode':'bicycle','distance_km':2.75},rider))
    assert calc['co2_emitted_kg']==0 and calc['co2_saved_kg']>0
    assert request('/api/v1/carbon/calculate',{'mode':'walk','distance_km':-1},rider)[0]==400
    before=data(request('/api/v1/points',token=rider))
    for distance in [1.25,2.5]:data(request('/api/v1/carbon/log',{'mode':'walk','distance_km':distance},rider))
    trip_body={'mode':'walk','distance_km':1.25,'client_id':'retry-test'}
    first=data(request('/api/v1/carbon/log',trip_body,rider))
    retry=data(request('/api/v1/carbon/log',trip_body,rider))
    assert first['id']==retry['id']
    with concurrent.futures.ThreadPoolExecutor() as pool:
        claims=list(pool.map(lambda _:data(request('/api/v1/habits/claim',{'habit_id':'green_plate'},rider)),range(2)))
    assert all(r['points_earned'] == 0 and r['proof'] == 'self_report' for r in claims)
    assert len({r['receipt_id'] for r in claims}) == 1
    # Use a fresh account with no historical activity. A check box is insufficient.
    learner = signup('Learner')
    missions = data(request('/api/v1/challenges', token=learner))
    assert len(missions) == len({m['category'] for m in missions}) == 3
    mission = missions[0]
    path = '/api/v1/challenges/' + mission['id'] + '/complete'
    assert request(path, {}, learner)[0] == 400
    assert request(path, {}, other)[0] == 404
    starting = data(request('/api/v1/points', token=learner))['total_points']
    entry = {'client_id': 'proof-' + suffix, 'title': 'Daily entry',
             'occurred_at': datetime.datetime.now(datetime.timezone.utc).isoformat(),
             'category': mission['category'], 'co2_delta_kg': 0.0}
    data(request('/api/v1/activities', entry, other))
    assert request(path, {}, learner)[0] == 400
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        logs = list(pool.map(lambda _: data(request('/api/v1/activities', entry, learner)), range(2)))
        receipts = list(pool.map(lambda _: data(request(path, {}, learner)), range(2)))
    assert logs[0]['id'] == logs[1]['id']
    assert all(r['proof_activity_id'] == logs[0]['id'] and r['points_earned'] == 0 for r in receipts)
    assert data(request('/api/v1/points',token=learner))['total_points'] == starting + mission['reward_points']
    evidence = data(request('/internal/tools/mission_receipts', {}, learner))
    assert any(m['id'] == mission['id'] and m['activity_id'] == logs[0]['id'] for m in evidence['missions'])
    assert data(request('/internal/tools/household_savings',
                        {'before':100,'after':60,'members':2}, learner))['per_person_inr'] == 20
    balance=data(request('/api/v1/points',token=rider))
    ranks=data(request('/api/v1/leaderboard',token=rider))
    user=data(request('/api/v1/user/profile',token=rider))
    row=next(r for r in ranks if r['user_id']==user['id'])
    assert row['total_points']==balance['total_points'],(row,balance)
    aid=data(request('/api/v1/mutual-aid',{'category':'water','description':'Test water request','latitude':19.2183,'longitude':72.9781},rider))
    nearby=data(request('/api/v1/mutual-aid?lat=19.2183&lon=72.9781&radius_km=5',token=other))
    assert any(r['id']==aid['id'] for r in nearby)
    statuses=[]
    with concurrent.futures.ThreadPoolExecutor() as pool:
        statuses=list(pool.map(lambda token:request(f"/api/v1/mutual-aid/{aid['id']}/coordinate",{},token)[0],[other,driver]))
    assert sorted(statuses)==[200,400],statuses
    departure=(datetime.datetime.now(datetime.timezone.utc)+datetime.timedelta(hours=1)).isoformat()
    listing=data(request('/api/v1/carpool',{'origin':'Test pickup','destination':'Test destination','departure_at':departure,'seats_available':1,'price_points':0,'pickup_lat':19.2183,'pickup_lon':72.9781,'route_geometry':{'type':'LineString','coordinates':[[72.9781,19.2183],[72.99,19.23]]}},driver))
    matches=data(request('/api/v1/carpool/nearby?lat=19.2183&lon=72.9781&radius_km=5',token=rider))
    assert any(r['id']==listing['id'] for r in matches)
    passing=data(request('/api/v1/carpool',{'origin':'Far pickup','destination':'Nearby corridor','departure_at':departure,'seats_available':2,'pickup_lat':19.5,'pickup_lon':72.9781,'route_geometry':{'type':'LineString','coordinates':[[72.9781,19.5],[72.9781,19.2183]]}},driver))
    matches=data(request('/api/v1/carpool/nearby?lat=19.2183&lon=72.9781&radius_km=2',token=rider))
    assert any(r['id']==passing['id'] for r in matches)
    assert request('/api/v1/carpool',{'origin':'Invalid','destination':'Invalid','departure_at':departure,'seats_available':1,'pickup_lat':19.2183,'pickup_lon':72.9781,'route_geometry':{'type':'Point','coordinates':[72.9781,19.2183]}},driver)[0]==400
    with concurrent.futures.ThreadPoolExecutor() as pool:
        statuses=list(pool.map(lambda token:request(f"/api/v1/carpool/{listing['id']}/book",{},token)[0],[rider,other]))
    assert sorted(statuses)==[200,400],statuses
    report=data(request('/api/v1/reports',{'report_type':'garbage','description':'Disposable test report','latitude':19.2183,'longitude':72.9781,'severity':3,'photo_url':'data:image/jpeg;base64,test'},rider))
    assert report['photo_url']=='data:image/jpeg;base64,test' and report['latitude']==19.2183
    cards=data(request('/api/v1/learn/cards',token=rider))
    if cards:
        with concurrent.futures.ThreadPoolExecutor() as pool:
            results=list(pool.map(lambda _:data(request(f"/api/v1/learn/cards/{cards[0]['id']}/complete",{},rider)),range(2)))
        assert sum(r['points_earned'] for r in results)==cards[0]['points_reward'],results
    assert request('/api/v1/rewards/redeem',{'reward_id':'unknown'},rider)[0]==400
    receipt=data(request('/api/v1/rewards/redeem',{'reward_id':'plant_tree'},rider))
    assert receipt['status']=='pending_fulfillment'
    assert data(request('/api/v1/points',token=rider))['total_points']==receipt['balance']
    assert request('/api/v1/auth/google', {'id_token':'not-a-token'})[0] in (401,503)
    assert request('/api/v1/auth/google/link', {'id_token':'not-a-token'})[0] == 401
    auth_email=f'auth-security-{uuid.uuid4().hex}@example.test'
    auth_user=data(request('/api/v1/auth/register',{'email':auth_email,'password':'OriginalPassword123!','display_name':'Security test'}))
    auth_token=auth_user['token']
    assert request('/api/v1/auth/login',{'email':auth_email,'password':'wrong-password'})[0]==401
    assert request('/api/v1/auth/password',{'current_password':'wrong-password','new_password':'NewPassword123!'},auth_token)[0]==401
    assert request('/api/v1/auth/password',{'current_password':'OriginalPassword123!','new_password':'NewPassword123!'},auth_token)[0]==200
    assert request('/api/v1/user/profile',token=auth_token)[0]==401
    assert request('/api/v1/auth/login',{'email':auth_email,'password':'OriginalPassword123!'})[0]==401
    # The rotation second is deliberately invalidated, including same-second tokens.
    time.sleep(2)
    renewed=data(request('/api/v1/auth/login',{'email':auth_email.upper(),'password':'NewPassword123!'}))
    assert request('/api/v1/user/profile',token=renewed['token'])[0]==200
    print('PASS: auth, carbon decimals, ledger/ranks, civic attachments, aid coordination, carpool concurrency, idempotent learning claims')
if __name__=='__main__':run()
