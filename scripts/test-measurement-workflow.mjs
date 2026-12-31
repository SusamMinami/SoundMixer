// node --experimental-strip-types --test scripts/test-measurement-workflow.mjs
import test from 'node:test'
import assert from 'node:assert/strict'
import {
  wizardPlan, wizardTotalSteps, channelVerificationStep, connectStep,
  ambientStep, levelStep, placementStep, subwooferStep, measurementStep,
  curveStep, resultStep, routeAfterLevel, routeAfterDistance, routeAfterSubwoofer,
  routeBeforePlacement, routeBeforeSubwoofer, routeBeforeMeasurement,
  legacyDistanceRoute, formalMeasurementDeviceType,
} from '../src/models/workflow.ts'

const base = ['/device','/channels','/connect','/ambient','/level']
for (const type of ['wired','bluetooth-pc','2.1','4.0','5.1']) {
  for (const mode of ['fixed-position','whole-room']) {
    test(`${type} ${mode}: one complete plan, consistent step numbers and next/back transitions`, () => {
      const expected = [...base,
        ...(mode === 'fixed-position' ? ['/placement'] : []),
        ...(type === '2.1' ? ['/subwoofer'] : []),
        '/measure','/curve','/complete']
      const plan = wizardPlan(type, mode)
      assert.deepEqual(plan, expected)
      assert.equal(wizardTotalSteps(type, mode), expected.length)
      assert.deepEqual([channelVerificationStep(), connectStep(), ambientStep(), levelStep()], [2,3,4,5])
      const step = route => expected.indexOf(route)+1
      assert.equal(measurementStep(type,mode),step('/measure'))
      assert.equal(curveStep(type,mode),step('/curve'))
      assert.equal(resultStep(type,mode),step('/complete'))
      assert.equal(resultStep(type,mode),wizardTotalSteps(type,mode))
      assert.equal(routeAfterLevel(type,mode),expected[5])
      assert.equal(routeBeforeMeasurement(type,mode),expected[step('/measure')-2])
      if (mode === 'fixed-position') {
        assert.equal(placementStep(type),step('/placement'))
        assert.equal(routeBeforePlacement(type),expected[step('/placement')-2])
        assert.equal(routeAfterDistance(type,mode),expected[step('/placement')])
      }
      if (type === '2.1') {
        assert.equal(subwooferStep(type,mode),step('/subwoofer'))
        assert.equal(routeBeforeSubwoofer(type,mode),expected[step('/subwoofer')-2])
        assert.equal(routeAfterSubwoofer(mode),expected[step('/subwoofer')])
      }
      assert.equal(legacyDistanceRoute(mode),mode==='whole-room'?'/measure':'/placement')
      assert(!plan.includes('/hdmi-50'))
    })
  }
}
test('explicit physical layout wins over endpoint/transport channel counts',()=>{
  assert.equal(formalMeasurementDeviceType('2.1','2.1',6,false,true),'2.1')
  assert.equal(formalMeasurementDeviceType('2.0','2.0',6,false,true),'wired')
  assert.equal(formalMeasurementDeviceType('4.0','4.0',6,false,true),'4.0')
  assert.equal(formalMeasurementDeviceType('5.1','5.1',2,false,true),'5.1')
  assert.equal(formalMeasurementDeviceType('2.0','2.0',2,true,true),'bluetooth-pc')
  for(const channels of [2,4,5,6]) assert.equal(formalMeasurementDeviceType('5.0','5.0',channels,false,true),null)
  assert.equal(formalMeasurementDeviceType('auto','5.0',5,false,true),null)
  assert.equal(formalMeasurementDeviceType('auto','5.1',6,false,true),'5.1')
  assert.equal(formalMeasurementDeviceType('auto','4.0',4,false,true),'4.0')
})
