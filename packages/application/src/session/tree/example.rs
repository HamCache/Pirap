use std::collections::BTreeSet;

use pirap_domain::request::{Body, RawLanguage, Request};
use pirap_domain::tree_order::order_entry;
use pirap_domain::{
    Actor, DocKind, DocPath, Document, Extra, FileStem, Group, HeaderEntry, LocalMap, Scripts,
    SecretMap, TabMenu, VarName, Variable,
};

use super::super::request_menu::open_groups_around;
use super::super::{Notice, SessionError, WorkspaceSession};
use super::TreeError;
use super::plan::written;
use crate::ports::{ManyChanges, NewContent, PrivateValues};
use crate::tabs;

const TITLE: &str = "JSONPlaceholder";
const BASE_URL: &str = "https://jsonplaceholder.typicode.com";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExampleWords {
    pub about: String,
    pub base_url: String,
    pub user_id: String,
    pub post_id: String,
    pub list_posts: String,
    pub get_post: String,
    pub list_comments: String,
    pub create_post: String,
    pub replace_post: String,
    pub change_title: String,
    pub delete_post: String,
    pub list_users: String,
    pub get_user: String,
    pub list_completed_todos: String,
}

struct Sample {
    name: &'static str,
    method: &'static str,
    address: &'static str,
    id: Option<&'static str>,
    body: Option<&'static str>,
    script: &'static str,
    docs: String,
}

impl Sample {
    fn request(self) -> Request {
        let mut request = Request {
            name: self.name.to_owned(),
            method: self.method.to_owned(),
            scripts: Scripts {
                after_response: self.script.to_owned(),
                ..Scripts::default()
            },
            docs: self.docs,
            ..Request::default()
        };
        request.type_address(self.address);
        if let (Some(id), Some(row)) = (self.id, request.path_variables.first_mut()) {
            *row = HeaderEntry::new(row.name.clone(), id);
        }
        if let Some(text) = self.body {
            request.body = Body::Raw {
                language: RawLanguage::Json,
                text: text.to_owned(),
                extra: Extra::new(),
            };
        }
        request
    }
}

fn folders(words: &ExampleWords) -> [(&'static str, Vec<Sample>); 3] {
    let sample = |name, method, address, script, docs: &String| Sample {
        name,
        method,
        address,
        id: None,
        body: None,
        script,
        docs: docs.clone(),
    };
    let of_the_post = |sample: Sample| Sample {
        id: Some("{{post_id}}"),
        ..sample
    };
    let posts = vec![
        sample(
            "List posts",
            "GET",
            "{{base_url}}/posts?userId={{user_id}}",
            "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('every post belongs to the user', () => {
    const user = Number(pm.variables.get('user_id'));
    pm.expect(pm.response.json().every((post) => post.userId === user)).to.eql(true);
});
const posts = pm.response.json();
if (posts.length > 0) {
    pm.collectionVariables.set('post_id', posts[0].id);
}
",
            &words.list_posts,
        ),
        of_the_post(sample(
            "Get a post",
            "GET",
            "{{base_url}}/posts/:id",
            "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('it is the post that was asked for', () => {
    pm.expect(pm.response.json().id).to.eql(Number(pm.variables.get('post_id')));
});
",
            &words.get_post,
        )),
        of_the_post(sample(
            "List comments",
            "GET",
            "{{base_url}}/posts/:id/comments",
            "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('every comment is on that post', () => {
    const post = Number(pm.variables.get('post_id'));
    pm.expect(pm.response.json().every((comment) => comment.postId === post)).to.eql(true);
});
",
            &words.list_comments,
        )),
        Sample {
            body: Some(
                "{\n  \"title\": \"Hello from Pirap\",\n  \"body\": \"My first post\",\n  \"userId\": {{user_id}}\n}",
            ),
            ..sample(
                "Create a post",
                "POST",
                "{{base_url}}/posts",
                "pm.test('status is 201', () => pm.response.to.have.status(201));
pm.test('the new post has an id', () => pm.expect(pm.response.json().id).to.eql(101));
",
                &words.create_post,
            )
        },
        of_the_post(Sample {
            body: Some(
                "{\n  \"id\": {{post_id}},\n  \"title\": \"A replaced title\",\n  \"body\": \"A replaced body\",\n  \"userId\": {{user_id}}\n}",
            ),
            ..sample(
                "Replace a post",
                "PUT",
                "{{base_url}}/posts/:id",
                "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('the title is replaced', () => {
    pm.expect(pm.response.json().title).to.eql('A replaced title');
});
",
                &words.replace_post,
            )
        }),
        of_the_post(Sample {
            body: Some("{\n  \"title\": \"A new title\"\n}"),
            ..sample(
                "Change the title",
                "PATCH",
                "{{base_url}}/posts/:id",
                "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('the title is changed', () => pm.expect(pm.response.json().title).to.eql('A new title'));
",
                &words.change_title,
            )
        }),
        of_the_post(sample(
            "Delete a post",
            "DELETE",
            "{{base_url}}/posts/:id",
            "pm.test('status is 200', () => pm.response.to.have.status(200));
",
            &words.delete_post,
        )),
    ];
    let users = vec![
        sample(
            "List users",
            "GET",
            "{{base_url}}/users",
            "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('there are users', () => pm.expect(pm.response.json().length > 0).to.eql(true));
",
            &words.list_users,
        ),
        Sample {
            id: Some("{{user_id}}"),
            ..sample(
                "Get a user",
                "GET",
                "{{base_url}}/users/:id",
                "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('the user has an e-mail address', () => {
    pm.expect(pm.response.json().email.includes('@')).to.eql(true);
});
",
                &words.get_user,
            )
        },
    ];
    let todos = vec![sample(
        "List completed todos",
        "GET",
        "{{base_url}}/todos?userId={{user_id}}&completed=true",
        "pm.test('status is 200', () => pm.response.to.have.status(200));
pm.test('every todo is completed', () => {
    pm.expect(pm.response.json().every((todo) => todo.completed)).to.eql(true);
});
",
        &words.list_completed_todos,
    )];
    [("Posts", posts), ("Users", users), ("Todos", todos)]
}

fn variables(words: &ExampleWords) -> Result<Vec<Variable>, TreeError> {
    let variables = [
        ("base_url", BASE_URL, &words.base_url),
        ("user_id", "1", &words.user_id),
        ("post_id", "1", &words.post_id),
    ];
    variables
        .into_iter()
        .map(|(name, value, about)| {
            Ok(Variable {
                description: about.clone(),
                ..Variable::plain(VarName::parse(name)?, value)
            })
        })
        .collect()
}

fn documents(
    collection: &DocPath,
    title: String,
    words: &ExampleWords,
) -> Result<Vec<(DocPath, Document)>, TreeError> {
    let mut documents = Vec::new();
    let mut folder_order = Vec::new();
    for (folder_name, samples) in folders(words) {
        let folder = collection.folder_in(&FileStem::from_name(folder_name)?);
        let folder = folder.map_err(|_| TreeError::OutsideACollection)?;
        folder_order.push(order_entry(&folder));
        let mut request_order = Vec::new();
        for sample in samples {
            let request = folder.request_in(&FileStem::from_name(sample.name)?);
            let request = request.map_err(|_| TreeError::OutsideACollection)?;
            request_order.push(order_entry(&request));
            documents.push((request, Document::Request(Box::new(sample.request()))));
        }
        let group = Group {
            name: folder_name.to_owned(),
            order: request_order,
            ..Group::default()
        };
        documents.push((folder, Document::Folder(group)));
    }
    let mut group = Group {
        name: title,
        variables: variables(words)?,
        order: folder_order,
        ..Group::default()
    };
    group
        .extra
        .insert("docs".to_owned(), words.about.clone().into());
    documents.push((collection.clone(), Document::Collection(group)));
    Ok(documents)
}

impl WorkspaceSession {
    pub fn create_example_collection(
        &self,
        words: &ExampleWords,
        actor: &Actor,
    ) -> Result<DocPath, TreeError> {
        if !matches!(actor, Actor::User | Actor::Mcp { .. }) {
            return Err(TreeError::MayNotCreate);
        }
        self.work_on_this_branch(|notices| {
            if self.follow_git(notices) {
                return Err(SessionError::BranchMoved.into());
            }
            let (collection, title) = self.free_example_place()?;
            let documents = documents(&collection, title, words)?;
            let first = first_request(&documents)?;
            let finder = self.state().finder.clone();
            let mut changes = ManyChanges::default();
            let mut touched = BTreeSet::new();
            for (path, document) in documents {
                touched.insert(path.clone());
                changes.writes.push(NewContent {
                    path,
                    text: written(document, &finder)?,
                    secrets: SecretMap::new(),
                    locals: LocalMap::new(),
                    as_open_as: None,
                    beside: PrivateValues::default(),
                });
            }
            self.change_many(changes, notices)?;
            self.read_again(&touched);
            notices.push(Notice::DocumentsChanged(touched.iter().cloned().collect()));
            self.record_save(&collection, None, actor, notices);
            self.state().change_workspace(|workspace| {
                for path in &touched {
                    open_groups_around(workspace, path);
                }
                tabs::open_as_a_preview(workspace, TabMenu::Request, &first);
                workspace.was_opened(&first);
            });
            notices.push(Notice::TabsChanged);
            self.write_what_waits(notices)?;
            Ok(collection)
        })
    }

    fn free_example_place(&self) -> Result<(DocPath, String), TreeError> {
        let state = self.state();
        let numbered = (2_u32..).map(|number| format!("{TITLE} {number}"));
        let title = std::iter::once(TITLE.to_owned())
            .chain(numbered)
            .find(|title| {
                state
                    .check_name_is_free(DocKind::Collection, None, title, None)
                    .is_ok()
            });
        let title = title.ok_or(TreeError::NameTaken)?;
        let stems = FileStem::numbered(&title)?;
        let path = state.free_path(DocKind::Collection, None, stems)?;
        Ok((path, title))
    }
}

fn first_request(documents: &[(DocPath, Document)]) -> Result<DocPath, TreeError> {
    let mut requests = documents
        .iter()
        .map(|(path, _)| path)
        .filter(|path| path.kind() == DocKind::Request);
    requests
        .next()
        .cloned()
        .ok_or(TreeError::OutsideACollection)
}
