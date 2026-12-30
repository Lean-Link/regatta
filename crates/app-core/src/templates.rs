//! Projects to start from. Each line: indent, name | duration | predecessors | resources.

use crate::{App, Result};
use chrono::NaiveDate;
use core_model::{CostRate, Project, Resource, ResourceKind};
use serde_json::json;

pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// name | rate per hour | max units %; `*name | price | unit` is material.
    resources: &'static str,
    tasks: &'static str,
}

pub const TEMPLATES: &[Template] = &[
    Template {
        id: "software",
        name: "Software product release",
        about: "Discovery to launch for a small product team, with a beta and a hardening phase.",
        resources: "Product Manager|75|100
Designer|65|100
Backend Engineer|80|200
Frontend Engineer|75|100
QA Engineer|60|100
DevOps Engineer|85|50",
        tasks: "Discovery
 Interview customers|8d||Product Manager
 Write product brief|4d|2|Product Manager
 Agree success metrics|2d|3|Product Manager
 Brief approved|0d|4
Design
 Map user journeys|5d|5|Designer
 Design key screens|10d|7|Designer
 Usability test prototype|4d|8|Designer,Product Manager[50%]
 Design signed off|0d|9
Build
 Set up environments|4d|5|DevOps Engineer[50%]
 Design data model|5d|5,7SS+2d|Backend Engineer
 Build services|20d|13,12|Backend Engineer[200%]
 Build interface|18d|10,13|Frontend Engineer
 Integrate and fix|7d|14,15|Backend Engineer,Frontend Engineer
 Feature complete|0d|16
Quality
 Write test plan|4d|10|QA Engineer
 System testing|10d|17,19|QA Engineer
 Performance testing|5d|17|DevOps Engineer[50%]
 Fix defects|8d|20SS+3d|Backend Engineer,Frontend Engineer
Launch
 Run private beta|10d|20,22|Product Manager
 Prepare launch material|6d|10,17|Designer,Product Manager[50%]
 Release to production|1d|24,21|DevOps Engineer[50%]
 General availability|0d|26,25",
    },
    Template {
        id: "construction",
        name: "House construction",
        about: "A detached house from permits to handover, with material costs and inspections.",
        resources: "Site Manager|55|100
Architect|70|100
Groundworks Crew|160|100
Carpenters|45|400
Roofers|42|300
Electrician|50|200
Plumber|50|200
Finishers|38|400
*Concrete|140|m3
*Timber frame kit|28500|kit",
        tasks: "Permits and planning
 Prepare drawings|15d||Architect
 Apply for building permit|2d|2|Architect
 Permit review|20d|3
 Permit granted|0d|4
Groundworks
 Clear and level site|3d|5|Groundworks Crew,Site Manager
 Excavate foundations|4d|7|Groundworks Crew
 Pour foundations|3d|8|Groundworks Crew,Concrete[42]
 Cure concrete|7ed|9
 Foundation inspection|1d|10|Site Manager
Structure
 Order timber frame|15d|5|Site Manager[10%]
 Erect frame|12d|11,13|Carpenters[300%],Timber frame kit[1]
 Build roof|8d|14|Roofers[300%]
 Fit windows and doors|5d|14FS+2d|Carpenters[200%]
 House weathertight|0d|15,16
Services
 Electrical first fix|7d|17|Electrician[200%]
 Plumbing first fix|7d|17|Plumber[200%]
 Services inspection|1d|19,20|Site Manager
Interior
 Insulate and plasterboard|10d|21|Finishers[300%]
 Paint|8d|23|Finishers[200%]
 Kitchen and bathrooms|9d|24SS+4d|Carpenters[200%],Plumber
 Electrical second fix|4d|24|Electrician
Handover
 Final inspection|1d|25,26|Site Manager
 Correct snags|4d|28|Finishers[200%]
 Handover to owner|0d|29",
    },
    Template {
        id: "event",
        name: "Conference",
        about: "A two-day industry conference, planned back from the opening day.",
        resources: "Event Lead|60|100
Programme Editor|50|100
Marketing|48|100
Sponsorship|52|100
Operations|40|200
*Printed programme|3.5|copy",
        tasks: "Concept
 Define theme and audience|4d||Event Lead
 Build budget|3d|2|Event Lead
 Budget approved|0d|3
Venue
 Shortlist venues|6d|4|Operations
 Visit and negotiate|5d|6|Operations,Event Lead[50%]
 Contract signed|0d|7
Programme
 Call for speakers|20d|4|Programme Editor[50%]
 Select speakers|6d|10|Programme Editor
 Confirm schedule|5d|11,8|Programme Editor
 Print programme|7d|12|Printed programme[600]
Sponsors
 Write sponsor pack|4d|4|Sponsorship
 Sell sponsorship|35d|15|Sponsorship
Promotion
 Launch website|8d|8|Marketing
 Early-bird campaign|20d|18|Marketing
 Main campaign|25d|19,12|Marketing
Delivery
 Plan logistics|10d|8|Operations
 Brief crew|2d|22,20|Operations,Event Lead
 Build and rehearse|2d|23,13|Operations[200%],Event Lead
 Conference|2d|24,16|Event Lead,Operations[200%],Marketing
 Doors close|0d|25
 Survey and review|5d|26|Event Lead",
    },
];

/// Builds a template so that it starts on `start`.
pub fn template(id: &str, start: NaiveDate) -> Result<Project> {
    let t = TEMPLATES.iter().find(|t| t.id == id).ok_or("there is no such template")?;
    let mut app = App::new(std::path::PathBuf::new());
    app.project = Project::new(t.name, start);
    for line in t.resources.lines() {
        let mut cells = line.split('|');
        let name = cells.next().unwrap_or_default();
        let price: f64 = cells.next().and_then(|c| c.parse().ok()).unwrap_or(0.0);
        let last = cells.next().unwrap_or_default();
        let uid = app.project.alloc_uid();
        let mut r = match name.strip_prefix('*') {
            Some(name) => {
                let mut r = Resource::new(uid, name, ResourceKind::Material);
                r.material_label = last.into();
                r
            }
            None => {
                let mut r = Resource::new(uid, name, ResourceKind::Work);
                r.max_units = last.parse::<f64>().unwrap_or(100.0) / 100.0;
                r
            }
        };
        r.rate_tables[0][0] = CostRate { standard: price, overtime: price * 1.5, ..Default::default() };
        app.project.resources.push(r);
    }
    for (index, line) in t.tasks.lines().enumerate() {
        let level = 1 + line.len() - line.trim_start().len();
        let name = line.trim_start().split('|').next().unwrap_or_default();
        app.call("addTask", &json!({"index": index, "name": name, "level": level}))?;
    }
    // Links can point down the list, so they go in once every row exists.
    for (index, line) in t.tasks.lines().enumerate() {
        let cells: Vec<&str> = line.split('|').collect();
        let uid = app.project.tasks[index].uid;
        for (cell, field) in [(1, "duration"), (2, "predecessors"), (3, "resourceNames")] {
            if let Some(value) = cells.get(cell).filter(|v| !v.is_empty()) {
                app.call("setField", &json!({"uid": uid, "field": field, "value": value}))?;
            }
        }
    }
    Ok(app.project)
}
