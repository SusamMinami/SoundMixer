// Marker-free candidates only. Depth silhouettes cannot distinguish a cabinet
// from every other piece of furniture. Never publish a scan without review.
globalThis.createDepthScan = function createDepthScan() {
  const columns = 96, rows = 80
  const depths = new Float32Array(columns * rows)
  const tracks = []
  let last = -Infinity

  function observe(time, view, depth, toRoom) {
    if (time - last < 180 || !depth?.getDepthInMeters) return
    last = time
    const m = view.transform.matrix, p = view.projectionMatrix
    // WebXR depth is along -Z, not Euclidean range. Pixel origin is top left.
    const unproject = (u, v, d) => {
      const x = (2 * u - 1 + p[8]) * d / p[0]
      const y = (1 - 2 * v + p[9]) * d / p[5]
      return toRoom({
        x: m[12] + x*m[0] + y*m[4] - d*m[8],
        y: m[13] + x*m[1] + y*m[5] - d*m[9],
        z: m[14] + x*m[2] + y*m[6] - d*m[10],
      })
    }
    for (let v=0; v<rows; v++) for (let u=0; u<columns; u++) {
      depths[v*columns+u] = depth.getDepthInMeters((u+.5)/columns, (v+.5)/rows)
    }
    const faces = []
    for (let row=2; row<rows; row++) {
      const base = row * columns
      for (let a=1; a<columns-4; a++) {
        const start = depths[base+a]
        if (!(start > .4 && start < 7 && depths[base+a-1] > start+.11)) continue
        let b = a
        while (b<columns-1 && Math.abs(depths[base+b+1]-depths[base+b]) < .08) b++
        const end = depths[base+b]
        if (b-a < 3 || b >= columns-1 || !(depths[base+b+1] > end+.11)) continue
        const center = (start+end)/2
        const mid = (a+b)>>1
        if (Math.abs(depths[base+mid]-center) > .07) continue
        const l = unproject(a/columns,(row+.5)/rows,start)
        const r = unproject((b+1)/columns,(row+.5)/rows,end)
        const width = Math.hypot(r.x-l.x,r.z-l.z)
        if (width < .12 || width > 1.25 || Math.abs(l.y-r.y) > .15) continue
        const x = (l.x+r.x)/2, y = (l.y+r.y)/2, z = (l.z+r.z)/2
        const yaw = Math.atan2(l.z-r.z,r.x-l.x)*180/Math.PI
        let face = faces.find(f => f.row === row-1 && Math.hypot(x-f.x,z-f.z)<.12 && Math.abs(f.width-width)<.14)
        if (!face) {
          if (!(depths[base+mid-columns*2] > center+.09) || y < .15 || y > 3) continue
          face = {x,y,z,yaw,width,row,n:1,height:0}
          faces.push(face)
        } else {
          face.row = row
          face.height = face.y-y
          face.n++
          face.yaw += Math.atan2(Math.sin((yaw-face.yaw)*Math.PI/180), Math.cos((yaw-face.yaw)*Math.PI/180))*180/Math.PI/face.n
        }
        a=b
      }
    }
    for (const f of faces) {
      if (f.n<5 || f.height<.14 || Math.hypot(f.x,f.z)<.45) continue
      const track = tracks.find(t => Math.hypot(t.x-f.x,t.y-f.y,t.z-f.z)<.16 &&
        Math.cos((t.yaw-f.yaw)*Math.PI/180)>.94)
      if (!track) {
        if (tracks.length < 128) tracks.push({...f, hits:1, time})
      } else if (track.time !== time) {
        track.hits++
        track.time=time
        for (const k of ['x','y','z','width']) track[k]+=(f[k]-track[k])/track.hits
        track.height=Math.max(track.height,f.height)
        track.yaw+=((f.yaw-track.yaw+540)%360-180)/track.hits
      }
    }
  }
  function candidates(channels) {
    const bearings = {'front-left':-30,'front-right':30,center:0,'surround-left':-110,'surround-right':110}
    const used = new Set()
    const result = []
    for (const {id} of channels) {
      const matches = tracks.filter(t=>{
        if (used.has(t) || t.hits < 4 || Math.hypot(t.x,t.z)>10 || !Number.isFinite(t.yaw)) return false
        const bearing = Math.atan2(t.x,-t.z)*180/Math.PI
        if (id==='subwoofer') return t.y<.85 && t.width>.24 && t.height/t.width>.55 && t.height/t.width<1.65
        const front = id.startsWith('front')
        const limit = id==='center'?13:front?16:30
        return Math.abs(bearing-bearings[id])<limit &&
          (id==='center' ? t.width>.33 && t.height<t.width*.85 : t.height>t.width*1.1)
      }).sort((a,b)=>b.hits-a.hits)
      if (!matches.length || matches.some(t=>t!==matches[0] && t.hits>=matches[0].hits*.75)) continue
      const t=matches[0]
      used.add(t)
      result.push({id,x:t.x,y:t.y,z:t.z,yaw:((t.yaw+540)%360)-180})
    }
    return result
  }
  return {observe,candidates}
}
