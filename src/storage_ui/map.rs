use super::*;
use library::storage::Node;
use std::f32::consts::TAU;

const START: f32 = TAU / 6.;
const SPAN: f32 = TAU - START;
const LEVELS: usize = 7;

#[derive(Default)]
pub(crate) struct Map {
    focus: usize,
    forward: Vec<usize>,
    selected: Option<usize>,
}

struct ArcBand {
    id: usize,
    start: f32,
    end: f32,
    level: usize,
    color: Color32,
}

fn bands(nodes: &[Node], root: usize, start: f32, span: f32, level: usize, out: &mut Vec<ArcBand>) {
    if level >= LEVELS || nodes[root].bytes == 0 {
        return;
    }
    let mut cursor = start;
    for &id in &nodes[root].children {
        let width = span * (nodes[id].bytes as f64 / nodes[root].bytes as f64) as f32;
        // Sorted by size. Subpixel objects remain available in the list.
        if width < 0.006 {
            break;
        }
        let mid = (cursor + width * 0.5 - START) / SPAN;
        let color =
            ecolor::Hsva::new(0.015 + mid * 0.96, 0.96 - level as f32 * 0.032, 1., 1.).into();
        out.push(ArcBand {
            id,
            start: cursor,
            end: cursor + width,
            level,
            color,
        });
        bands(nodes, id, cursor, width, level + 1, out);
        cursor += width;
    }
}

impl ArcBand {
    fn paint(&self, mesh: &mut Mesh, center: Pos2, hole: f32, step: f32, active: bool) {
        let inner = hole + self.level as f32 * step;
        let outer = inner + step - 0.9;
        let gap = (0.5 / inner).min((self.end - self.start) * 0.16);
        let count = ((self.end - self.start) * outer / 4.).ceil().max(1.) as u32;
        let color = if active {
            self.color.lerp_to_gamma(Color32::WHITE, 0.43)
        } else {
            self.color
        };
        for i in 0..=count {
            let v = Vec2::angled(
                self.start + gap + (self.end - self.start - 2. * gap) * i as f32 / count as f32,
            );
            let k = mesh.vertices.len() as u32;
            mesh.colored_vertex(center + v * inner, color);
            mesh.colored_vertex(center + v * outer, color);
            if i > 0 {
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k, k - 1, k + 1);
            }
        }
    }
}

impl Map {
    pub(super) fn focus_folder(&mut self, id: usize) {
        self.focus = id;
        self.forward.clear();
        self.selected = None;
    }
    pub(crate) fn show(&mut self, ui: &mut Ui, report: &Report, label: &str, capacity: bool) {
        let nodes = &report.nodes;
        let root = self.focus;
        let here = &nodes[root];
        let title = |id: usize| {
            if id == 0 {
                label
            } else {
                nodes[id].name.as_str()
            }
        };
        let mut go = None;
        let mut trail = vec![root];
        while *trail.last().unwrap() != 0 {
            trail.push(nodes[*trail.last().unwrap()].parent);
        }
        trail.reverse();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(root != 0, Button::new("‹"))
                .on_hover_text("Parent folder")
                .clicked()
            {
                self.forward.push(root);
                go = Some(here.parent);
            }
            if ui
                .add_enabled(!self.forward.is_empty(), Button::new("›"))
                .on_hover_text("Forward")
                .clicked()
            {
                go = self.forward.pop();
            }
            for (i, &id) in trail.iter().enumerate() {
                if i > 0 && i + 3 < trail.len() {
                    if i == 1 {
                        ui.label("…");
                    }
                    continue;
                }
                if i > 0 {
                    ui.colored_label(MUTED, "›");
                }
                if ui
                    .selectable_label(id == root, panels::brief(title(id), 19))
                    .on_hover_text(title(id))
                    .clicked()
                {
                    go = Some(id);
                    self.forward.clear();
                }
            }
        });
        let mut arcs = Vec::new();
        bands(nodes, root, START, SPAN, 0, &mut arcs);
        let width = ui.available_width();
        let size = (width * 0.59).min((ui.ctx().content_rect().height() - 430.).clamp(285., 590.));
        let hole = size * 0.112;
        let levels = arcs
            .iter()
            .filter(|a| a.end - a.start > 0.025)
            .map(|a| a.level + 1)
            .max()
            .unwrap_or(1)
            .max(4);
        let step = (size * 0.49 - hole) / levels as f32;
        arcs.retain(|a| a.level < levels);
        let mut picked = None;
        let mut hover = None;
        ui.horizontal_top(|ui| {

            let (rect,response)=ui.allocate_exact_size(vec2(width*0.58,size),Sense::click());
            let center=rect.center();
            if let Some(pos)=response.hover_pos() {
                let delta=pos-center;
                let radius=delta.length();
                let theta=(delta.angle()-START).rem_euclid(TAU)+START;
                if radius<hole && root!=0 {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    if response.clicked(){self.forward.push(root);go=Some(here.parent);}
                } else if radius>=hole {
                    let level=((radius-hole)/step) as usize;
                    hover=arcs.iter().find(|a|a.level==level && theta>=a.start && theta<a.end).map(|a|a.id);
                    if hover.is_some(){
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        if response.clicked(){picked=hover;}
                    }
                }
            }
            ui.vertical(|ui|{
                ui.set_width(ui.available_width()-6.);
                ui.spacing_mut().item_spacing.y=4.;
                ui.spacing_mut().button_padding.y=2.;
                ui.add_space(6.);
                ui.horizontal(|ui|{
                    ui.label(RichText::new(panels::brief(title(root),20)).size(19.));
                    ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.label(RichText::new(units(here.bytes)).size(19.));});
                });
                ui.separator();
                let mut highlighted=hover.unwrap_or(root);
                while highlighted!=root && nodes[highlighted].parent!=root { highlighted=nodes[highlighted].parent; }
                ScrollArea::vertical().id_salt(("folders",root)).max_height(size-144.).auto_shrink([false,false])
                  .show_rows(ui,23.,here.children.len(),|ui,range|{
                    for i in range {
                        let id=here.children[i];
                        let node=&nodes[id];
                        let color=arcs.iter().find(|a|a.id==id).map_or(Color32::GRAY,|a|a.color);
                        let active=highlighted==id || self.selected==Some(id);
                        let label=format!("{}   {}",node.name,units(node.bytes));
                        let res=ui.add_sized([ui.available_width(),23.],Button::new("").frame(active).selected(active));
                        res.widget_info(||WidgetInfo::labeled(WidgetType::Button,true,&label));
                        if res.hovered(){hover=Some(id);}
                        if res.clicked(){picked=Some(id);}
                        let row=res.rect.shrink2(vec2(8.,0.));
                        let p=ui.painter();
                        p.circle_filled(row.left_center()+vec2(4.,0.),3.8,color);
                        let font=FontId::proportional(15.);
                        let text=p.layout(node.name.clone(),font.clone(),INK,f32::INFINITY);
                        let mut clip=row;
                        clip.max.x-=106.;
                        p.with_clip_rect(clip.intersect(p.clip_rect())).galley(row.left_center()+vec2(17.,-text.size().y*0.5),text,INK);
                        p.text(row.right_center()-vec2(15.,0.),Align2::RIGHT_CENTER,units(node.bytes),font.clone(),INK);
                        if node.folder {p.text(row.right_center(),Align2::RIGHT_CENTER,"›",font,MUTED);}
                        res.on_hover_text(label);
                    }
                  });
                ui.separator();
                if root==0 && capacity && report.capacity>=report.free && report.capacity>0 {
                    let used=report.capacity-report.free;
                    for (label,n) in [("Used outside map",used.saturating_sub(here.bytes)),("Free space",report.free)] {
                        ui.horizontal(|ui|{
                            ui.colored_label(MUTED,label).on_hover_text("The map counts visible file sizes. Protected, skipped and hidden files and filesystem overhead can also use space.");
                            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{ui.label(units(n));});
                        });
                    }
                }else{note(ui,format!("{} items",here.children.len()));}
            });
            let mut mesh=Mesh::default();
            for arc in &arcs {
                arc.paint(&mut mesh,center,hole,step,Some(arc.id)==hover.or(self.selected));
            }
            let p=ui.painter();
            p.add(Shape::mesh(mesh));
            p.circle_stroke(center,hole-1.,Stroke::new(1_f32,Color32::from_white_alpha(55)));
            let total=units(nodes[hover.or(self.selected).unwrap_or(root)].bytes).replace(' ',"\n");
            p.text(center,Align2::CENTER_CENTER,total,FontId::proportional((hole*0.39).min(22.)),INK);
        });
        if let Some(id) = picked {
            if nodes[id].folder {
                go = Some(id);
                self.forward.clear();
            } else {
                self.selected = if self.selected == Some(id) {
                    None
                } else {
                    Some(id)
                };
            }
        }
        if let Some(id) = go {
            self.focus = id;
            self.selected = None;
        }
        if let Some(mut id) = hover.or(self.selected) {
            let bytes = nodes[id].bytes;
            let mut path = vec![];
            while id > 0 {
                path.push(title(id));
                id = nodes[id].parent;
            }
            path.reverse();
            ui.add(Label::new(format!("{}  ·  /{}", units(bytes), path.join("/"))).truncate());
        } else {
            note(
                ui,
                "Select a folder to explore it. Click the center to go up one level.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wedges_partition_parent_by_bytes() {
        let nodes = vec![
            Node {
                bytes: 100,
                children: vec![1, 2, 4],
                ..Default::default()
            },
            Node {
                bytes: 75,
                children: vec![3],
                ..Default::default()
            },
            Node {
                bytes: 25,
                ..Default::default()
            },
            Node {
                bytes: 75,
                ..Default::default()
            },
            Node::default(),
        ];
        let mut arcs = vec![];
        bands(&nodes, 0, START, SPAN, 0, &mut arcs);
        assert_eq!(arcs.len(), 3);
        assert_eq!(arcs[1].level, 1);
        assert_eq!(arcs[1].end, arcs[0].end);
        assert_eq!(arcs[0].end, arcs[2].start);
        assert!((arcs[0].end - START - SPAN * 0.75).abs() < 1e-5);
        assert!((arcs[2].end - TAU).abs() < 1e-5);
    }
}
