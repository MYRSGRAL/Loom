def extend(code, source, portable):
    host = source("LoomGame/TileColliders") + r"""
struct P2BodyDef { enum Kind {case `static`}; var type:Kind;var position:V2 }
struct P2ShapeDef {var oneWay=false;var sensor=false;var userData:Int32=0}
enum Shape {case box(halfWidth:Float,halfHeight:Float,center:V2,angle:Float,radius:Float);case polygon([V2],radius:Float)}
final class P2World {
    var output=[String]()
    func point(_ p:V2)->String{"\(p.x.bitPattern) \(p.y.bitPattern)"}
    func createBody(_ b:P2BodyDef)->Int32{ output.append("body "+point(b.position));return 1 }
    func addShape(_ id:Int32,_ shape:Shape,_ def:P2ShapeDef){
        switch shape{
        case let .box(w,h,c,_,_): output.append("box "+point(c)+" "+point(V2(w,h))+" \(def.oneWay ? 1 : 0) \(def.userData)")
        case let .polygon(vertices,_):output.append("poly "+vertices.map(point).joined(separator:" "))
        }
    }
}
"""
    host += portable("Tiles2D", "extension P2World")
    cases = r"""
    case "b":
        let gid=UInt32(truncatingIfNeeded:a[1])
        let set=LoomTileset(image:"a",tileWidth:3,tileHeight:5,columns:1,tileCount:1,tiles:[0:LoomTileInfo(collision:[.solid,.oneWay,.slopeLeft,.slopeRight,.custom][a[0]],trigger:"door")])
        let layer=LoomTileLayer(name:"g",width:3,height:1,gids:[gid,0,gid])
        let map=LoomTilemap(width:3,height:1,tileWidth:3,tileHeight:5,tilesets:[set],layers:[layer])
        let layout=P2TileLayout(map,origin:CGPoint(x:31,y:17),scale:f(2))
        let c=map.colliders(region:LoomTileRect(x:0,y:0,width:16,height:16))
        let world=P2World()
        _ = world.createTileBody(c,layout:layout,scale:f(3),shape:P2ShapeDef()){_ in 1}
        return world.output.joined(separator:" ")
"""
    return code.replace("func answer(",host+"\nfunc answer(").replace('    case "r":',cases+'    case "r":')
