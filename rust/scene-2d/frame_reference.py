def extend(code, source, portable):
    sprite = portable("GameRules2D", "    struct Sprite {", "    struct Tilemap {")
    code = code.replace("enum LoomGameRules2D {", "enum LoomGameRules2D {\n" + sprite)
    host = """
struct Style { var id = "s" }
final class Element { var style = Style() }
enum Value { case null, string(String) }
struct Actor { var id: Int32 = 0; var walking = false; var steering: Bool?; var facing: Float = 1 }
struct Controller { var state: State; struct State {var facing: Float; var mode: Mode}; struct Mode { var name: String } }
final class Image { let width = 8, height = 2 }
final class Layer { var contents: Image?; var contentsRect = CGRect.zero; var transform = 1.0 }
enum LoomPluginLayerPose { static let identity = 1.0; static func scale(x: Double, y:Double) -> Double { x } }
final class Drawing { let layer = Layer(); var shown: Int32 = -1; var shownFlip = false; var shownAtlas = false }
typealias P2GameDrawing = Drawing
extension LoomGameRules2D.Sprite { var picture: Drawing? {drawing} }
final class Game {
    var sprites = [LoomGameRules2D.Sprite]()
    var controllers = [Controller]()
    var notes = [(String,[Value])]()
    var atlases = ["a":Image()]
    func controllerIndex(_ id: Int32) -> Int? { nil }
}
struct LoomBodyPose {var dx:CGFloat;var dy:CGFloat;var cos:CGFloat;var sin:CGFloat}
struct Config {var scale:Float = 2}
final class BodyWorld {
    var positions=[SIMD2<Float>]()
    func interpolatedTransform(_ id:Int32,alpha:Float)->(p:SIMD2<Float>,q:SIMD2<Float>){(positions[Int(id)],SIMD2(1,0))}
}
final class Simulation {
    let world=BodyWorld()
    var config=Config()
    var poses=[LoomBodyPose]()
    static let maxEventsPerFrame = 16
    let game = Game()
    var index = [ObjectIdentifier:Int]()
    var bodies = [Actor]()
    var handlers = Set<String>()
"""
    host += portable("PhysicsSimulation", "    @inline(__always) func pose(_ body: Int32", "    public func detach")
    host += portable("Sprites2D", "    func queueSpriteEvent", "    func pruneSprites")
    host += source("Loom2D/Game2D", "    func drawSprite(", "    func readAtlas")
    host += r"""
    init(_ count:Int, _ moving:Int) {
        let sheet = LoomSpriteSheet(image:"a",frameWidth:2,frameHeight:2,columns:4,clips:[
            LoomSpriteClip(name:"idle",frames:[0],fps:0), LoomSpriteClip(name:"walk",frames:[1,2,3],fps:12)])
        for i in 0..<count {
            let e = Element()
            index[ObjectIdentifier(e)] = i
            bodies.append(Actor(walking:i<moving))
            world.positions.append(.zero);poses.append(LoomBodyPose(dx:0,dy:0,cos:1,sin:0))
            game.sprites.append(LoomGameRules2D.Sprite(element:e,sheet:sheet,atlas:"a",playing:i<moving,drawing:Drawing()))
        }
    }
    @inline(never) func frame(_ dt:Double,_ moving:Int,_ tick:Int) -> Int {
        for i in 0..<moving {
            bodies[i].facing = (tick+i)&1 == 0 ? -1 : 1
            world.positions[i]=SIMD2(Float((i+tick)%2048),Float((i+2*tick)%1024))
            poses[i]=pose(Int32(i),CGPoint(x:1,y:2),alpha:1)
        }
        stepSprites(dt)
        for i in game.sprites.indices { drawSprite(i) }
        var sum = 0
        for i in 0..<moving { let p=game.sprites[i].picture!; sum += Int(p.shown)*2 + (p.shownFlip ? 1 : 0) + Int(poses[i].dx+poses[i].dy+3) }
        return sum
    }
}
@inline(never) func chunks(_ tiles:LoomGameRules2D.Tilemap,_ tick:Int)->Int {
    let view=CGRect(x:tick%14000,y:0,width:1280,height:720)
    let p=LoomTilemapPicture(tiles,visible:view,arts:[:])
    return p.chunks.reduce(0){ $0 + $1.index + $1.change }
}
func measure(_ count:Int,_ moving:Int,_ loops:Int){
    let n=count==0 ? 1000 : 1
    let layer=LoomTileLayer(name:"g",width:n,height:n,gids:Array(repeating:1,count:n*n))
    let map=LoomTilemap(width:n,height:n,tileWidth:16,tileHeight:16,layers:[layer])
    let tiles=LoomGameRules2D.Tilemap(map:map,changes:Array(repeating:1,count:((n+15)/16)*((n+15)/16)))
    let s=Simulation(count,moving)
    var sum=0
    let start=DispatchTime.now().uptimeNanoseconds
    for i in 0..<loops { sum += count==0 ? chunks(tiles,i) : s.frame(1.0/60,moving,i) }
    print(DispatchTime.now().uptimeNanoseconds-start,sum)
}
if CommandLine.arguments.count==4 {
    let a=CommandLine.arguments.dropFirst().compactMap(Int.init)
    measure(a[0],a[1],a[2])
}
"""
    code = code.replace('    case "r":', r'''    case "s":
        let s=Simulation(4,2)
        var result=[String]()
        for i in 0..<24 {
            _ = s.frame(d(0),2,i+a[1])
            for sprite in s.game.sprites {
                let p=sprite.picture!
                result.append("\(p.shown) \(p.shownFlip ? 1 : 0) " + rect(p.layer.contentsRect))
            }
        }
        return result.joined(separator:" ")
    case "r":''')
    return code.replace("func answer(", host+"\nfunc answer(")
