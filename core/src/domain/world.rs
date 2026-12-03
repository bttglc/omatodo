//! Everything the rules need to look at at once: tasks (to-dos, projects, headings) and areas,
//! with lookups for the containment hierarchy.

use std::collections::HashMap;

use super::area::Area;
use super::tag::{ChecklistItem, Tag};
use super::task::{Kind, Task};

#[derive(Debug, Clone, Default)]
pub struct World {
    pub tasks: Vec<Task>,
    pub areas: Vec<Area>,
    pub tags: Vec<Tag>,
    index: HashMap<i64, usize>,
    area_index: HashMap<i64, usize>,
    tag_index: HashMap<i64, usize>,
    children_by_project: HashMap<i64, Vec<usize>>,
    headings_by_project: HashMap<i64, Vec<usize>>,
    task_tags: HashMap<i64, Vec<i64>>,
    checklists: HashMap<i64, Vec<ChecklistItem>>,
}

impl World {
    pub fn new(tasks: Vec<Task>, areas: Vec<Area>) -> World {
        let mut index = HashMap::with_capacity(tasks.len());
        let mut children_by_project: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut headings_by_project: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, t) in tasks.iter().enumerate() {
            index.insert(t.id, i);
            if let Some(project) = t.project {
                match t.kind {
                    Kind::Todo if !t.is_template() => children_by_project.entry(project).or_default().push(i),
                    Kind::Heading => headings_by_project.entry(project).or_default().push(i),
                    _ => {}
                }
            }
        }
        for list in children_by_project.values_mut() {
            list.sort_by(|&a, &b| {
                let (ta, tb) = (&tasks[a], &tasks[b]);
                (ta.index, ta.created, ta.uid.as_str()).cmp(&(tb.index, tb.created, tb.uid.as_str()))
            });
        }
        for list in headings_by_project.values_mut() {
            list.sort_by(|&a, &b| {
                let (ta, tb) = (&tasks[a], &tasks[b]);
                (ta.index, ta.created, ta.uid.as_str()).cmp(&(tb.index, tb.created, tb.uid.as_str()))
            });
        }
        let area_index = areas.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        World { tasks, areas, index, area_index, children_by_project, headings_by_project, ..World::default() }
    }

    /// Adds tags and (task, tag) links.
    pub fn with_tags(mut self, tags: Vec<Tag>, links: Vec<(i64, i64)>) -> World {
        let tag_index: HashMap<i64, usize> = tags.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        for (task, tag) in links {
            self.task_tags.entry(task).or_default().push(tag);
        }
        for ids in self.task_tags.values_mut() {
            ids.sort_by(|a, b| {
                let ta = tag_index.get(a).map(|&i| &tags[i]);
                let tb = tag_index.get(b).map(|&i| &tags[i]);
                match (ta, tb) {
                    (Some(x), Some(y)) => (x.index, x.uid.as_str()).cmp(&(y.index, y.uid.as_str())),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.cmp(b),
                }
            });
        }
        self.tags = tags;
        self.tag_index = tag_index;
        self
    }

    pub fn with_checklists(mut self, items: Vec<ChecklistItem>) -> World {
        for item in items {
            self.checklists.entry(item.task_id).or_default().push(item);
        }
        for list in self.checklists.values_mut() {
            list.sort_by(|a, b| (a.index, a.uid.as_str()).cmp(&(b.index, b.uid.as_str())));
        }
        self
    }

    pub fn tag(&self, id: i64) -> Option<&Tag> {
        self.tag_index.get(&id).map(|&i| &self.tags[i])
    }

    /// A task's own tags, in tag order.
    pub fn tags_of(&self, task: i64) -> Vec<&Tag> {
        let ids = self.task_tags.get(&task).map(Vec::as_slice).unwrap_or(&[]);
        ids.iter().filter_map(|id| self.tag(*id)).collect()
    }

    /// Whether a task carries the tag itself or through its project.
    pub fn has_tag(&self, task: &Task, tag: i64) -> bool {
        let own = |id: i64| self.task_tags.get(&id).is_some_and(|tags| tags.contains(&tag));
        own(task.id) || self.project_of(task).is_some_and(|p| own(p.id))
    }

    pub fn checklist(&self, task: i64) -> &[ChecklistItem] {
        self.checklists.get(&task).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn task(&self, id: i64) -> Option<&Task> {
        self.index.get(&id).map(|&i| &self.tasks[i])
    }

    pub fn area(&self, id: i64) -> Option<&Area> {
        self.area_index.get(&id).map(|&i| &self.areas[i])
    }

    /// The project a to-do or heading sits in.
    pub fn project_of(&self, task: &Task) -> Option<&Task> {
        task.project.and_then(|id| self.task(id)).filter(|p| p.kind == Kind::Project)
    }

    /// A task's own area, or its project's.
    pub fn area_of(&self, task: &Task) -> Option<&Area> {
        task.area
            .or_else(|| self.project_of(task).and_then(|p| p.area))
            .and_then(|id| self.area(id))
    }

    /// Iterator over to-dos of a project (any status), in manual order. Zero allocation.
    pub fn children_iter(&self, project: i64) -> impl Iterator<Item = &Task> {
        self.children_by_project.get(&project).into_iter().flat_map(|idxs| idxs.iter().map(|&i| &self.tasks[i]))
    }

    /// To-dos of a project (any status), in manual order. Hidden repeat templates are not to-dos.
    pub fn children(&self, project: i64) -> Vec<&Task> {
        self.children_iter(project).collect()
    }

    /// Iterator over headings of a project, in manual order. Zero allocation.
    pub fn headings_iter(&self, project: i64) -> impl Iterator<Item = &Task> {
        self.headings_by_project.get(&project).into_iter().flat_map(|idxs| idxs.iter().map(|&i| &self.tasks[i]))
    }

    /// Headings of a project, in manual order.
    pub fn headings(&self, project: i64) -> Vec<&Task> {
        self.headings_iter(project).collect()
    }
}
