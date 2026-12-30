// The scene stays in millimetres up to projection. RGB values are display
// referred, matching the unorm colour space of egui's native textures.
struct Scene {
    view: vec4f,    // NDC units / mm, centre y, distance to floor
    pose: vec4f,    // yaw, tilt, controller separation, generation
    left: vec4f,
    right: vec4f,
    studio: vec4f,  // environment, display power, wallpaper/photo/live (0/1/2), half width
    keys_l: vec4f,
    keys_r: vec4f,
    canvas: vec4f, // logical width and height, inset fraction, standard/native/Eclipse (0/1/2)
    panes: array<vec4f,6>,
};
@group(0) @binding(0) var<uniform> s: Scene;
@group(0) @binding(1) var photo: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var markings: texture_2d<f32>;
const distance = 875.;
const camera = -.145;
fn rx(v:vec3f, t:f32)->vec3f {
    return vec3f(v.x, cos(t)*v.y-sin(t)*v.z, sin(t)*v.y+cos(t)*v.z);
}
fn ry(v:vec3f, t:f32)->vec3f {
    return vec3f(cos(t)*v.x+sin(t)*v.z,v.y,-sin(t)*v.x+cos(t)*v.z);
}
struct Surface {
    @builtin(position) clip: vec4f,
    @location(0) pos:vec3f,
    @location(1) n:vec3f,
    @location(2) uv:vec2f,
    @location(3) @interpolate(flat) attrs:vec3f,
    @location(4) local:vec3f,
};
@vertex fn mesh(@location(0) p:vec3f,@location(1) n:vec3f,@location(2) m:f32,
    @location(3) uv:vec2f,@location(4) side:f32,@builtin(instance_index) inst:u32)->Surface {
    // Turn detached Joy-Con 2 inward to expose the rail without moving the screen.
    let twist=side*smoothstep(5.,26.,s.pose.z)*select(0.,0.64,s.pose.w>.5);
    let pivot=vec3f(side*118.,0.,0.);
    let orig=ry(p-pivot,twist)+pivot+vec3f(side*s.pose.z,0.,0.);
    var v=ry(rx(orig,s.pose.y),s.pose.x);
    var normal=ry(rx(ry(n,twist),s.pose.y),s.pose.x);
    if inst==0u {v.y=-2.*s.view.w-v.y; normal.y=-normal.y;}
    v=rx(v,camera);
    normal=rx(normal,camera);
    if s.canvas.w>1.5 {
        // A light bank in perspective. Straight-on previews stay level.
        let angle=-.055*sin(s.pose.x);
        let roll=mat2x2f(vec2f(cos(angle),sin(angle)),vec2f(-sin(angle),cos(angle)));
        v=vec3f(roll*v.xy,v.z);
        normal=vec3f(roll*normal.xy,normal.z);
    }
    let w=1.-v.z/distance;
    let ndc=vec4f(v.xy*s.view.xy+vec2f(s.canvas.z,s.view.z)*w,.4-v.z/520.,w);
    return Surface(ndc,v,normal,uv,vec3f(m,side,f32(inst)),p);
}
fn sat(v:f32)->f32{return clamp(v,0.,1.);}
fn sq(x:f32)->f32{return x*x;}
fn noise(p:vec2f)->f32 {
    let v=fract(vec3f(p.xyx)*vec3f(.1031,.103,.0973));
    let x=v+dot(v,v.yzx+33.33);
    return fract((x.x+x.y)*x.z)-.5;
}
fn blue()->vec3f{
    if s.canvas.w>1.5 {
        if s.studio.x==1. {return vec3f(.20,.90,.72);}
        if s.studio.x==2. {return vec3f(.90,.27,.62);}
        return vec3f(.10,.57,1.);
    }
    if s.studio.x==1. {return vec3f(.17,.76,.66);}
    if s.studio.x==2. {return vec3f(.8,.85,.9);}
    if s.studio.x==3. {return vec3f(.54,.64,.88);}
    return vec3f(.23,.46,1.);
}
fn pink()->vec3f{
    if s.canvas.w>1.5 {
        if s.studio.x==1. {return vec3f(.18,.48,1.);}
        if s.studio.x==2. {return vec3f(1.,.66,.16);}
        return vec3f(1.,.38,.145);
    }
    if s.studio.x==1. {return vec3f(.17,.43,.98);}
    if s.studio.x==2. {return vec3f(.94,.87,.8);}
    if s.studio.x==3. {return vec3f(.79,.76,.81);}
    return vec3f(1.,.33,.54);
}
// Thin caustics along the crests of layered, translucent ribbons.
fn ribbon(base:vec3f,d:f32,colour:vec3f,light:vec3f,phase:f32)->vec3f{
    let within=smoothstep(-.001,.003,d);
    let rim=exp(-abs(d)*165.);
    let glow=exp(-abs(d)*20.);
    let fibres=.96+.04*sin(380.*d+15.*phase)*sin(86.*d);
    let depth=0.15+.82*exp(-max(0.,d)*(5.+3.5*sin(phase)));
    let inner=colour*depth*fibres+light*(.19*glow+.36*rim);
    return mix(base+colour*.11*glow,inner,within)+light*.18*rim;
}
fn wallpaper(uv:vec2f)->vec3f{
    let x=uv.x;
    let y=uv.y;
    let l=vec3f(.02,.77,1.);
    let p=vec3f(.58,.2,1.);
    let r=vec3f(1.,.12,.4);
    let hot=vec3f(1.,.55,.18);
    let light=mix(vec3f(.6,.99,1.),vec3f(1.,.8,.65),x);
    let tint=mix(mix(l,p,smoothstep(.05,.57,x)),r,smoothstep(.52,.91,x));
    var c=mix(vec3f(.012,.035,.19),vec3f(.28,.032,.38),x)+.34*tint*exp(-sq((y-.54)*3.));
    c+=vec3f(.01,.27,.55)*exp(-sq((x-.17)*3.)-sq((y-.22)*3.));
    c=ribbon(c,y-.29+.23*sin(x*5.22+1.84)+x*.16,mix(vec3f(.03,.24,.95),p,x),light*.54,x*6.);
    c=ribbon(c,y-.29+.29*sin(x*5.57+2.40),mix(tint,hot,smoothstep(.7,1.2,x)),light*.69,x*5.5);
    let curve=.515+.255*sin(5.34*x+.36)-.19*x;
    c=ribbon(c,y-curve+.065*sin(x*8.),tint*.67,light*.65,x*6.5);
    c=ribbon(c,y-curve-.012,tint,light,x*5.+1.);
    c=ribbon(c,y-.75+.32*sin(x*4.78-1.71)+.30*x,mix(mix(vec3f(.01,.19,1.),p,smoothstep(.17,.65,x)),hot,smoothstep(.53,.96,x)),light,x*5.-2.);
    c=ribbon(c,y-.91+.24*sin(x*6.2-1.4)+.31*x,mix(vec3f(.05,.14,.66),r,x),light*.58,x*8.);
    c+=.16*vec3f(.92,.18,1.)*exp(-sq((x-.6)*4.)-sq((y-.44)*5.));
    return c;
}
fn eclipse_wallpaper(uv:vec2f)->vec3f {
    let x=uv.x;
    let y=uv.y;
    let cool=blue();
    let hot=pink();
    let ink=mix(cool,hot,smoothstep(.06,.98,x));
    var c=mix(vec3f(.013,.022,.12),vec3f(.12,.018,.19),x);
    c+=.44*cool*exp(-sq(3.*x)-sq((y-.22)*4.));
    c+=.28*hot*exp(-sq(3.*(1.-x))-sq((y-.61)*4.));
    for (var i=0;i<5;i++) {
        let layer=f32(i);
        let d=y-.24-.13*layer-.22*sin(4.8*x-1.4+layer*.56)+.32*x;
        c=mix(c,c*.25+ink*(.21+.28*exp(-abs(d)*6.)),smoothstep(-.005,.004,d));
        c+=ink*exp(-abs(d)*23.)*.34+vec3f(.92,.77,1.)*.32*exp(-abs(d)*150.);
    }
    let a=(uv-.5)*vec2f(4.45,2.47)+.5;
    if all(a>vec2f(0.)) && all(a<vec2f(1.)) {
        let mask=textureSampleLevel(markings,linear_sampler,vec2f(a.x*.5+select(.5,0.,s.pose.w>.5),a.y),0.).a;
        c=mix(c,vec3f(1.),mask);
    }
    return c;
}
fn live_pixel(uv:vec2f)->vec3f {
    // USB preview images and NRO textures are already in display space.
    // Fit nonstandard streams without cutting off the original frame.
    let size=vec2f(textureDimensions(photo));
    let aspect=size.x*9./(size.y*16.);
    let coord=(uv-.5)*max(vec2f(1.),vec2f(1./aspect,aspect))+.5;
    if any(coord<vec2f(0.)) || any(coord>vec2f(1.)) {return vec3f(0.);}
    return textureSampleLevel(photo,linear_sampler,coord,0.).rgb;
}
// Recessed legends on the curved shoulder paddles. Top view is +Y.
fn segment_distance(pt:vec2f,a:vec2f,b:vec2f)->f32 {
    let v=b-a;
    return length(pt-a-v*clamp(dot(pt-a,v)/dot(v,v),0.,1.));
}
fn shoulder_letter(q:vec2f,right:bool)->f32{
    let stem=segment_distance(q,vec2f(-.68,-1.),vec2f(-.68,1.));
    if !right {return min(stem,segment_distance(q,vec2f(-.68,-1.),vec2f(.62,-1.)));}
    let bowl=abs(length(vec2f(max(0.,q.x-.14),q.y-.50))-.5);
    return min(stem,min(select(3.,bowl,q.x>=-.68),segment_distance(q,vec2f(-.06,0.),vec2f(.72,-1.))));
}
fn shoulder_legend(p:vec3f)->f32{
    let rear=p.z< -5.37;
    let q=vec2f(p.x-sign(p.x)*116.4,-p.z-select(1.50,11.25,rear));
    if !rear {return shoulder_letter(q,p.x>0.);}
    let z=q+vec2f(1.,0.);
    let ends=segment_distance(vec2f(z.x,abs(z.y)),vec2f(-.7,1.),vec2f(.7,1.));
    return min(shoulder_letter(q-vec2f(1.,0.),p.x>0.),min(ends,segment_distance(z,vec2f(-.7,-1.),vec2f(.7,1.))));
}
@fragment fn shade(f:Surface)->@location(0) vec4f {
    let surface=i32(f.attrs.x);
    // Only the physical display receives live video. Bypass the glass
    // highlights, wallpaper and logo so dark scenes and small text stay true.
    if surface==2 && s.studio.z>1.5 && s.studio.y>.5 {
        return vec4f(live_pixel(f.uv),1.);
    }
    let n=normalize(f.n);
    let v=normalize(vec3f(0.,0.,distance)-f.pos);
    let rd=reflect(-v,n);
    let edge=pow(1.-sat(dot(n,v)),3.);
    let pair=select(s.left.rgb,s.right.rgb,f.attrs.y>0.);
    let shell=select(s.keys_l,s.keys_r,f.attrs.y>0.);
    let keys=select(s.keys_l,s.keys_r,f.attrs.y>0.);
    let cool=blue();
    let warm=pink();
    let key=normalize(vec3f(-.52,.84,.76));
    let light=0.54+0.68*sat(dot(key,n))+.12*n.y;
    var paint=vec3f(.15,.156,.175);
    var gloss=.7;
    var spec=1.;
    var grain=.023;
    switch surface {
        case 3: { paint=select(pair,select(vec3f(.166,.174,.199),shell.rgb*.91,shell.w>0.),s.pose.w>0.5); }
        case 4: { paint=pair*1.12;gloss=.4; }
        case 5: { paint=vec3f(.103,.109,.13); }
        case 6: { paint=vec3f(.129,.132,.142);gloss=.59;grain=.035; }
        case 7: { paint=vec3f(.02,.022,.029);gloss=.13;spec=.26; }
        case 8: { paint=vec3f(.74,.765,.798);gloss=.1; }
        case 9: { paint=vec3f(.54,.565,.62);gloss=1.;spec=2.; }
        case 10: { paint=vec3f(.42,.435,.47);gloss=.5; }
        case 11: { paint=vec3f(.168,.17,.174);gloss=.64;grain=.037; }
        case 12: { paint=vec3f(.24); }
        case 13: { paint=vec3f(.12); }
        case 14: { paint=select(vec3f(.14,.145,.16),keys.rgb,keys.w>0. && s.pose.w<.5);gloss=.89; }
        case 15: {
            let a=textureSampleLevel(markings,linear_sampler,vec2f(f.uv.x*.5+select(.5,0.,s.pose.w>.5),f.uv.y),0.).a;
            if a<.48 {discard;}
            paint=vec3f(.88,.9,.948);gloss=.18;
        }
        case 19: {
            // Recess both USB-C sockets through the tablet shell.
            if f.local.y < -56. && length(vec2f(max(abs(f.local.x)-3.,0.),f.local.z))<2.22 {discard;}
            if f.local.y>56. && length(vec2f(max(abs(f.uv.x)-3.,0.),f.uv.y))<2.22 {discard;}
        }
        case 20: {paint=vec3f(.44,.46,.51);gloss=.85;spec=1.35;grain=.012;}
        case 22: {paint=pair*.39;gloss=.23;spec=.18;}
        case 21: {paint=vec3f(.84,.61,.32);gloss=.72;spec=1.15;grain=.006;}
        case 18: {
            if s.left.w>.5 {discard;}
            paint=vec3f(.145,.151,.168);gloss=.64;
        }
        case 16,17: {
            if s.left.w<.5{discard;}
            paint=select(vec3f(.21,.22,.24),vec3f(.14,.15,.17),surface==17);
        }
        default: {}
    }
    let band=exp(-sq((rd.y-.73)*5.))*.23 + exp(-sq((rd.x+.85)*8.))*.19;
    let rim=cool*sat(-n.x*.95+.1)*.34+warm*sat(n.x*.95-.1)*.29;
    let softbox=pow(sat(dot(rd,normalize(vec3f(.04,.28,1.)))),24.)*.081+pow(sat(dot(rd,key)),16.)*.36+pow(sat(dot(rd,normalize(vec3f(.74,.72,.54)))),27.)*.32;
    var col=paint*light+rim*(.22+edge*.85)*spec+gloss*(band+softbox+edge*.17);
    if surface==3 && s.pose.w>.5 {
        let adjacent=abs(f.local.x)-117.62;
        let elev=f.local.y-select(29.35,-0.72,f.attrs.y>.0);
        let radius=length(vec2f(adjacent,elev));
        if f.local.z>6.5 { col*=1.-.33*exp(-max(radius-9.,0.)*.52); }
        if f.local.z< -6.5 {
            // A strip light picks up the changing normals as the shoulder
            // curves from the release recess into the broad back of the grip.
            let wrap=smoothstep(22.,35.,f.local.y)*smoothstep(6.8,9.5,-f.local.z);
            let strip=pow(sat(dot(rd,normalize(vec3f(.52*sign(rd.x),.12,1.)))),13.);
            col+=vec3f(.076,.081,.089)*strip*wrap;
            let tag=abs(f.local.x)-108.;
            let oval=length(vec2f(tag,max(abs(f.local.y-15.)-6.1,0.)));
            if abs(oval-1.9)<.19 {col*=.4;}
            if (abs(tag)<1. && abs(f.local.y-15.)<6. && fract(f.local.y*.95)>.38) ||
               (abs(tag)<3.5 && f.local.y<4. && f.local.y> -28. && fract(f.local.y*1.6)>.3 && sin(tag*3.)>-.18) {col*=.61;}
        }
    }
    if surface==5 && s.pose.w>.5 && f.local.y>30. && abs(f.local.x)>101. {
        // Molded keys pick up a softer reflection than the bezel.
        col=mix(col,paint*light+vec3f(.045)*edge+gloss*softbox,.57);
    }
    if s.pose.w>.5 && f.uv.y>=1. && f.local.z < -9. && abs(f.attrs.y)>.5 && surface!=7 {
        // Grazing highlights on the rolled inner lip and the outer return.
        let u=f.uv.x;
        let highlight=.086*exp(-sq((u-.21)/.084))+.062*exp(-sq((u-.84)/.035));
        let face=smoothstep(.09,.31,u)*(1.-smoothstep(.68,.76,u));
        col+=vec3f(.96,.985,1.)*(highlight+.05*face)*(.75+.4*sat(n.z));
    }
    // A shallow engraved channel with a dark floor and opposed bevels.
    if s.pose.w>.5 && f.uv.y>=1. && f.local.y>52. && abs(abs(f.local.x)-116.4)<3. && surface!=7 {
        let dist=shoulder_legend(f.local);
        let delta=vec3f(.026,0.,.043);
        let slope=(shoulder_legend(f.local+delta)-shoulder_legend(f.local-delta))*10.;
        let rim=smoothstep(.045,.115,dist)*(1.-smoothstep(.115,.19,dist));
        col=mix(col,col*.38,1.-smoothstep(.07,.16,dist))+vec3f(.27)*rim*slope;
    }
    if surface==14 && s.pose.w>.5 && f.local.z < -7. && abs(f.local.x)<113. && f.local.y<43. {
        col=paint*light+vec3f(.065)*edge+.36*softbox+.035;
    }
    if surface==6 && s.pose.w>.5 && f.local.z>13.4 {
        let offset=abs(vec2f(abs(f.local.x)-117.62,f.local.y-select(29.35,-.72,f.attrs.y>0.)));
        let d=length(offset);
        if d>5.58 && d<7.73 {col*=.63+.37*smoothstep(.055,.149,min(offset.x,offset.y));}
        if d<5.54 {col+=.042*sat(n.z);}
    }
    col+=grain*noise(f.clip.xy);
    if surface==1 || surface==2 {
        let d=rd.x-.56*rd.y;
        let strip=smoothstep(-.67,-.653,d)*(1.-smoothstep(-.60,-.1,d));
        let strip2=smoothstep(.46,.49,d)*(1.-smoothstep(.51,.94,d));
        let env=vec3f(.76,.83,1.)*(.02+.15*strip+.09*strip2+.062*smoothstep(-.44,.54,d)+.16*edge+.065*sat(rd.y))+.018*rim;
        col=vec3f(.009,.016,.036)+env+grain*.25*noise(f.clip.xy);
        if surface==2 && s.studio.y>0.5 {
            var display:vec3f;
            if s.studio.z>0.5 {
                display=textureSampleLevel(photo,linear_sampler,f.uv,0.).rgb;
            } else if s.canvas.w>1.5 {
                display=eclipse_wallpaper(f.uv);
            } else {
                display=wallpaper(f.uv);
            }
            if s.canvas.w<1.5 && s.studio.z<.5 && s.studio.x==3. {
                let coord=(f.uv-.5)*vec2f(4.45,2.47)+.5;
                display=mix(display*.76,vec3f(.018,.021,.048),.20);
                let textuv=vec2f(coord.x*.5+select(.5,0.,s.pose.w>.5),coord.y);
                let mask=textureSampleLevel(markings,linear_sampler,textuv,0.).a;
                if all(coord>vec2f(0.)) && all(coord<vec2f(1.)){display=mix(display,vec3f(.945,.96,.986),mask);}
            }
            col+=display*(1.-.56*edge);
        }
    }
    // The lower instance is the virtual image below the studio floor.
    return vec4f(col,select(.40,1.,f.attrs.z>.5));
}
@vertex fn triangle(@builtin(vertex_index) id:u32)->@builtin(position) vec4f{
    let p=array<vec2f,3>(vec2f(-1.,-1.),vec2f(3.,-1.),vec2f(-1.,3.));
    return vec4f(p[id],0.,1.);
}
@fragment fn studio(@builtin(position) px:vec4f)->@location(0) vec4f{
    let dim=vec2f(textureDimensions(photo));
    let screen=px.xy/dim;
    let point=screen*s.canvas.xy;
    var edge=5000.;
    var normal=vec2f(0.,-1.);
    if s.canvas.z>0. {
        for(var i=0;i<6;i++){
            let pane=s.panes[i];
            if pane.z<=0. || pane.w<=0. { continue; }
            let radius=select(min(pane.z,pane.w),21.,i==0 || pane.w>50.);
            let coord=point-pane.xy;
            let q=abs(coord)-pane.zw+radius;
            let d=length(max(q,vec2f(0.)))+min(0.,max(q.x,q.y))-radius;
            if d<edge{
                edge=d;
                let outward=sign(coord)*max(q,vec2f(0.));
                normal=outward/max(.001,length(outward));
            }
        }
    }
    let inside=1.-smoothstep(-.62,.62,edge);
    // On systems without AppKit, refract the actual underlying studio,
    // including the reflected hardware, along the rounded glass bevel.
    let bend=inside*exp(-abs(edge)*.14)*14.;
    let uv=screen-normal*bend/s.canvas.xy;
    let stage_width=1.-s.canvas.z;
    let floor_y=.5-.5*s.view.z+.5*s.view.y*s.view.w*cos(camera);
    let f=(uv.y-floor_y);
    let centered=(uv.x-.5-s.canvas.z*.5)/stage_width;
    let p=vec2f(centered*dim.x*stage_width/dim.y,uv.y-.54);
    let cool=blue();
    let warm=pink();
    let radial=exp(-dot(p*vec2f(1.36,2.0),p*vec2f(1.36,2.0))*1.5);
    let wall=vec3f(.046,.049,.081)+vec3f(.173,.154,.28)*radial;
    let spread=exp(-sq((f+.09)*4.7));
    let shadeL=cool*exp(-sq((centered+.30)*4.5));
    let shadeR=warm*exp(-sq((centered-.30)*4.5));
    let pool=(shadeL*.45+shadeR*.34);
    let fade=smoothstep(-.11,-.005,f);
    var bg=wall+pool*spread+.072*spread;
    let floor_light=(.21+.35*exp(-sq(centered*2.7)))*exp(-max(f,0.)*9.6);
    let ground=vec3f(.054,.058,.087)+(pool+.18)*floor_light+.088*radial;
    bg=mix(bg,ground,fade);
    let width=s.view.x*s.studio.w*.49/stage_width;
    let len=width*(abs(cos(s.pose.x))+.08);
    let shadow=f+centered*sin(s.pose.x)*.105;
    let span=max(0.,abs(centered)-len*.70);
    bg*=1.-.84*exp(-sq(span/.114)-sq(shadow/.042));
    bg*=1.-.38*exp(-sq(span/.081)-sq(shadow/.017));
    bg=mix(vec3f(.041,.044,.074),bg,smoothstep(-.02,.38,uv.y));
    bg=mix(bg,vec3f(.042,.046,.076),smoothstep(.8,1.10,uv.y)*.74);
    if s.studio.x==1. {
        // Low-frequency, window-space light across the full width. Only
        // the contact shadow and the reflected console use stage coordinates.
        let sea=exp(-sq((uv.y-.39+.13*uv.x)*2.9)-sq((uv.x-.20)*1.85));
        let deep=exp(-sq((uv.y-.50)*2.55)-sq((uv.x-.90)*2.17));
        let sky=exp(-sq((uv.y-.15)*3.7)-sq((uv.x-.61)*2.8));
        let sheen=exp(-sq((f+.047)*7.2));
        bg=vec3f(.017,.051,.111)+vec3f(.014,.32,.32)*sea
           +vec3f(.035,.19,.436)*deep+vec3f(.031,.114,.23)*sky;
        bg+=(vec3f(.04,.16,.184)+mix(vec3f(.05,.14,.09),vec3f(.12,.12,.23),uv.x))*sheen*(.38+.62*exp(-sq(centered*2.1)));
        bg+=vec3f(.03,.10,.13)*exp(-sq((uv.y-.86)*4.6)-sq((uv.x-.15)*2.75));
        bg*=1.-.81*exp(-sq(span/.117)-sq(shadow/.039));
        bg*=1.-.45*exp(-sq(span/.082)-sq(shadow/.013));
    }else if s.studio.x==3. {
        let ground_h=exp(-sq((f+.035)*9.4));
        let stage=exp(-sq(centered*2.46));
        let wall_glow=exp(-sq((uv.y-.466)*3.3)-sq(centered*2.43));
        bg=vec3f(.061,.073,.102)+vec3f(.117,.153,.217)*wall_glow;
        bg+=vec3f(.172,.192,.23)*stage*ground_h;
        let rim = exp(-sq((f+.134)*4.15));
        let cyan = vec3f(.018,.137,.19)*exp(-sq((centered+.257)*4.7));
        let coral = vec3f(.19,.062,.041)*exp(-sq((centered-.267)*4.7));
        bg+=(cyan+coral)*(.50*rim+.28*ground_h);
        bg*=1.-.79*exp(-sq(span/.120)-sq(shadow/.035));
        bg*=1.-.47*exp(-sq(span/.082)-sq(shadow/.014));
        bg+=vec3f(.018,.062,.106)*exp(-sq((uv.x-.12)*3.4)-sq((uv.y-.39)*2.9));
        bg+=vec3f(.090,.024,.065)*exp(-sq((uv.x-.95)*3.7)-sq((uv.y-.44)*3.2));
    }else{
        bg+=cool*.205*exp(-sq((uv.x-.15)*2.7)-sq((uv.y-.44)*2.7));
        bg+=warm*.082*exp(-sq((uv.x-.06)*3.9)-sq((uv.y-.85)*3.3));
    }
    bg+=noise(px.xy)*.012;
    let sample=textureSampleLevel(photo,linear_sampler,uv,0.);
    if f>-.085 && sample.a<.67 {
        let radius=clamp((f+.017)*.048,.00068,.012);
        var lit=vec3f(0.);
        for(var i=0;i<13;i++){
            let angle=f32(i)*2.39996;
            let step=vec2f(cos(angle)*.55,sin(angle))*sqrt(f32(i)/13.);
            let bounce=textureSampleLevel(photo,linear_sampler,uv+step*radius,0.);
            lit+=select(vec3f(0.),bounce.rgb,bounce.a<.65);
        }
        bg+=lit*(select(.58,.39,s.studio.x==3.)/13.)*exp(-max(0.,f)*10.)*(1.-smoothstep(.14,.29,f));
    }
    let a=smoothstep(.42,1.,sample.a);
    let shade=1.-.21*exp(-max(edge,0.)*.078);
    let surface=mix(bg,sample.rgb,a)*shade;
    if s.canvas.z>0. && edge<1. {
        let spec=pow(abs(dot(normal,vec2f(-.55,-.835))),4.);
        let rim=(.16+.45*spec)*exp(-sq((edge+.56)*1.5));
        if s.canvas.w>.5 {
            // Premultiplied alpha reveals the system material behind the
            // Metal layer. Keep foreground glyphs on the top surface.
            let alpha=1.-inside;
            return vec4f(surface*alpha+vec3f(rim*.34),alpha);
        }
        let tint=vec3f(.042,.066,.10)+surface*.55;
        let light=vec3f(.84,.94,1.)*(.024+.046*(1.-uv.y)+rim+(.06+.15*spec)*exp(-abs(edge)*.20));
        return vec4f(mix(surface,tint+light,inside),1.);
    }
    return vec4f(surface,1.);
}
