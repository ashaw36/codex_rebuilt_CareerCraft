import {createDataSource,type JobActions,type ViewState,type WorkspaceDataSource} from "./api/data-source";
import {renderError,renderExperienceDialog,renderFitDialog,renderJobDialog,renderLoading,renderPage,renderPersonaDialog,renderProviderDialog} from "./features/pages";
import {completeOnboarding,needsOnboarding,renderOnboarding} from "./features/home/onboarding";
import {renderTaskCenter} from "./shared/components/task-center";
import {NavigationStore,routes,routeFromHash,type RouteId} from "./shared/state/navigation";
import {TaskStore} from "./shared/state/tasks";
import {bind as bindSkillsLearning} from "./features/actions/skills-learning";
import {bind as bindSettings} from "./features/actions/settings";
import {bind as bindResume} from "./features/actions/resume";
import {bind as bindReframe} from "./features/actions/reframe";
import {bind as bindExperience} from "./features/actions/experience";
import {bind as bindPersona} from "./features/actions/persona";
import {bind as bindJobUrl} from "./features/actions/job-url";
import {bind as bindResumeExtra} from "./features/actions/resume-extra";
export class App{
 readonly navigation=new NavigationStore();readonly tasks=new TaskStore();private state:ViewState={status:"loading"};private dialog=false;private overlay="";private readonly taskDeadlines=new Map<string,number>();
 constructor(private readonly root:HTMLElement,private readonly source:WorkspaceDataSource=createDataSource()){}
 mount(){this.render();void this.load();this.navigation.addEventListener("change",()=>this.render());this.tasks.addEventListener("change",()=>this.render());window.addEventListener("hashchange",()=>{const r=routeFromHash(location.hash);if(r!==this.navigation.current)this.navigation.navigate(r)})}
 private async load(){this.state={status:"loading"};this.render();try{this.state={status:"ready",data:await this.source.load()};this.render()}catch(error){const e=error as Partial<Error>;this.state={status:"error",error:{code:"UNAVAILABLE",message:e.message??"Local service unavailable",retryable:true}};this.render()}}
 private content(){return this.state.status==="loading"?renderLoading():this.state.status==="error"?renderError(this.state.error.message):renderPage(this.navigation.current,this.state.data)}
 private render(){this.root.innerHTML=`<div class="shell"><aside class="sidebar"><div class="brand"><span class="brand-mark">C</span><span>CareerCraft</span></div><nav aria-label="主导航">${routes.map(r=>`<button class="nav-item${r.id===this.navigation.current?" active":""}" data-route="${r.id}" ${r.id===this.navigation.current?'aria-current="page"':""}><span aria-hidden="true">${r.icon}</span><span>${r.label}</span></button>`).join("")}</nav><p class="local-note">数据默认保存在本机</p></aside><main id="main-content" tabindex="-1">${this.content()}</main>${renderTaskCenter(this.tasks.list())}</div>${needsOnboarding()?renderOnboarding():""}${this.dialog?renderExperienceDialog():""}${this.overlay}`;this.bind()}
 private bind(){
  this.root.querySelectorAll<HTMLElement>("[data-route]").forEach(n=>n.addEventListener("click",()=>this.navigation.navigate(n.dataset.route as RouteId)));
  this.root.querySelectorAll<HTMLElement>("[data-route-jump]").forEach(n=>n.addEventListener("click",()=>this.navigation.navigate(n.dataset.routeJump as RouteId)));
  this.root.querySelectorAll<HTMLElement>("[data-onboarding-start],[data-onboarding-skip]").forEach(n=>n.addEventListener("click",()=>{completeOnboarding();this.render()}));
  this.root.querySelectorAll<HTMLElement>("[data-dismiss-task]").forEach(n=>n.addEventListener("click",()=>this.tasks.dismiss(n.dataset.dismissTask??"")));
  this.root.querySelectorAll<HTMLElement>("[data-cancel-task]").forEach(n=>n.addEventListener("click",()=>void this.cancelTask(n.dataset.cancelTask??"")));
  this.root.querySelector<HTMLElement>('[data-action="retry-load"]')?.addEventListener("click",()=>void this.load());
  this.root.querySelectorAll<HTMLElement>('[data-action="add-experience"]').forEach(n=>n.addEventListener("click",()=>{this.dialog=true;this.render()}));
  this.root.querySelector<HTMLElement>("[data-close-dialog]")?.addEventListener("click",()=>{this.dialog=false;this.render()});
  this.root.querySelector<HTMLElement>("[data-close-overlay]")?.addEventListener("click",()=>{this.overlay="";this.render()});
  this.root.querySelector<HTMLElement>('[data-action="add-persona"]')?.addEventListener("click",()=>{this.overlay=renderPersonaDialog();this.render()});
  this.root.querySelector<HTMLElement>('[data-action="add-provider"]')?.addEventListener("click",()=>{this.overlay=renderProviderDialog();this.render()});
  this.root.querySelector<HTMLElement>('[data-action="analyze-job"]')?.addEventListener("click",()=>{this.overlay=renderJobDialog(this.snapshot()?.personas??[]);this.render()});
  this.root.querySelectorAll<HTMLElement>("[data-edit-persona]").forEach(n=>n.addEventListener("click",()=>{const p=this.snapshot()?.personas.find(x=>x.id===n.dataset.editPersona);if(p){this.overlay=renderPersonaDialog(p);this.render()}}));
  this.root.querySelectorAll<HTMLElement>("[data-delete-persona]").forEach(n=>n.addEventListener("click",()=>void this.removePersona(n.dataset.deletePersona??"")));
  this.root.querySelectorAll<HTMLElement>("[data-fit-persona]").forEach(n=>n.addEventListener("click",()=>{this.overlay=renderFitDialog(n.dataset.fitPersona??"",this.snapshot()?.experiences??[]);this.render()}));
  this.root.querySelectorAll<HTMLElement>("[data-edit-provider]").forEach(n=>n.addEventListener("click",()=>{const p=this.snapshot()?.providers.find(x=>x.id===n.dataset.editProvider);if(p){this.overlay=renderProviderDialog(p);this.render()}}));
  this.root.querySelectorAll<HTMLElement>("[data-test-provider]").forEach(n=>n.addEventListener("click",()=>void this.testProvider(n.dataset.testProvider??"")));
  this.root.querySelector<HTMLFormElement>("[data-persona-form]")?.addEventListener("submit",e=>void this.savePersona(e));
  this.root.querySelector<HTMLFormElement>("[data-fit-form]")?.addEventListener("submit",e=>void this.saveFit(e));
  this.root.querySelector<HTMLFormElement>("[data-provider-form]")?.addEventListener("submit",e=>void this.saveProvider(e));
  this.root.querySelector<HTMLFormElement>("[data-job-form]")?.addEventListener("submit",e=>void this.saveJob(e));
  this.root.querySelectorAll<HTMLSelectElement>("[data-job-status]").forEach(n=>n.addEventListener("change",()=>void this.updateJobStatus(n.dataset.jobStatus??"",n.value)));
  this.root.querySelectorAll<HTMLElement>("[data-delete-job]").forEach(n=>n.addEventListener("click",()=>void this.deleteJob(n.dataset.deleteJob??"")));
  this.root.querySelectorAll<HTMLElement>("[data-delete-experience]").forEach(n=>n.addEventListener("click",()=>void this.deleteExperience(n.dataset.deleteExperience??"",Number(n.dataset.version??1))));
  this.root.querySelector<HTMLFormElement>("[data-experience-form]")?.addEventListener("submit",e=>void this.saveExperience(e));
  const ops:Record<string,string>={"generate-resume":"正在生成简历","analyze-job":"正在分析岗位","generate-learning":"正在生成学习路径","export-pdf":"正在导出 PDF","test-provider":"正在测试连接","import-experience":"正在导入经历"};
  this.root.querySelectorAll<HTMLButtonElement>("[data-action]").forEach(n=>{const action=n.dataset.action??"";const label=ops[action];if(label&&!['analyze-job','generate-resume','export-pdf','import-experience'].includes(action))n.addEventListener("click",()=>void this.demoTask(action,label));else if(!["add-persona","add-provider","add-experience","analyze-job","add-skill","generate-resume","export-pdf","import-experience"].includes(action)){n.disabled=true;n.title="该操作需要完整表单或选择上下文，当前版本暂不可用"}})
  bindSkillsLearning(this.root,this.source as WorkspaceDataSource&import("./api/data-source").SkillLearningActions,this.tasks,()=>this.load());
  bindSettings(this.root,this.source as WorkspaceDataSource&import("./api/data-source").V2Actions,this.tasks,()=>this.load());
  bindResume(this.root,this.source as WorkspaceDataSource&import("./api/data-source").ResumeActions,this.tasks,()=>this.load());
  bindReframe(this.root,this.source as WorkspaceDataSource&import("./api/data-source").ReframeActions,this.tasks,()=>this.load());
  bindExperience(this.root,this.source as WorkspaceDataSource&import("./api/data-source").ExperienceActions,this.tasks,()=>this.load());
  bindPersona(this.root,this.tasks);
  bindJobUrl(this.root,this.source as WorkspaceDataSource&import("./api/data-source").UrlActions,this.tasks);
  bindResumeExtra(this.root,this.source as WorkspaceDataSource&import("./api/data-source").ResumeActions,this.tasks);
  this.disableUnboundButtons();
 }
 private disableUnboundButtons(){const bound="[data-route],[data-route-jump],[data-onboarding-start],[data-onboarding-skip],[data-dismiss-task],[data-action],[data-close-dialog],[data-close-overlay],[data-delete-experience],[data-edit-persona],[data-delete-persona],[data-fit-persona],[data-reset-fit],[data-edit-provider],[data-test-provider],[data-delete-job],[data-reframe-job],[data-what-if],[data-edit-skill],[data-delete-skill],[data-complete-learning],[data-cancel-task],[data-retry-task]";this.root.querySelectorAll<HTMLButtonElement>("button").forEach(button=>{if(button.matches(bound)||button.type==="submit")return;button.disabled=true;button.title="此操作需要先完成对应数据选择或等待后端能力接入";button.setAttribute("aria-describedby","unavailable-action-note")});if(this.root.querySelector("button:disabled")&&!this.root.querySelector("#unavailable-action-note")){const note=document.createElement("p");note.id="unavailable-action-note";note.className="sr-only";note.textContent="不可用操作会说明所需的前置条件";this.root.append(note)}}
 private async saveExperience(event:SubmitEvent){event.preventDefault();const v=new FormData(event.currentTarget as HTMLFormElement);await this.source.addExperience({title:String(v.get("title")),organization:String(v.get("organization")),period:String(v.get("period")),kind:String(v.get("kind")) as "工作"|"项目"|"教育",original:String(v.get("original"))});this.dialog=false;await this.load()}
 private async deleteExperience(id:string,version:number){try{await this.source.deleteExperience(id,version);await this.load()}catch{this.tasks.upsert({id:crypto.randomUUID(),label:"删除经历",phase:"failed",message:"删除失败，记录可能已被修改，请刷新后重试。",retryable:true})}}
 private snapshot(){return this.state.status==="ready"?this.state.data:undefined}
 private async savePersona(event:SubmitEvent){event.preventDefault();const form=event.currentTarget as HTMLFormElement;const v=new FormData(form);const input={name:String(v.get("name")),targetRole:String(v.get("targetRole")),positioning:String(v.get("positioning"))};const id=form.dataset.id;try{id?await this.source.updatePersona(id,input):await this.source.createPersona(input);this.overlay="";await this.load()}catch(error){this.fail("保存角色",error)}}
 private async removePersona(id:string){try{await this.source.deletePersona(id);await this.load()}catch(error){this.fail("删除角色",error)}}
 private async saveFit(event:SubmitEvent){event.preventDefault();const form=event.currentTarget as HTMLFormElement;const personaId=form.dataset.personaId??"";const values=new FormData(form);try{await Promise.all([...values.entries()].map(([experienceId,score])=>this.source.setFitScore(personaId,experienceId,Number(score))));this.overlay="";await this.load()}catch(error){this.fail("保存评分",error)}}
 private async saveProvider(event:SubmitEvent){event.preventDefault();const form=event.currentTarget as HTMLFormElement;const v=new FormData(form);try{await this.source.saveProvider({id:String(v.get("name")),name:String(v.get("name")),baseUrl:String(v.get("baseUrl")),model:String(v.get("model")),apiKey:String(v.get("apiKey")),enabled:v.get("enabled")==="on",hasKey:false});this.overlay="";await this.load()}catch(error){this.fail("保存服务商",error)}}
 private async testProvider(name:string){try{await this.source.testProvider(name);this.tasks.upsert({id:crypto.randomUUID(),label:"测试连接",phase:"completed",message:"连接成功。",progress:100})}catch(error){this.fail("测试连接",error)}}
 private jobActions(){return this.source as WorkspaceDataSource&JobActions}
 private async saveJob(event:SubmitEvent){event.preventDefault();const v=new FormData(event.currentTarget as HTMLFormElement);try{await this.jobActions().analyzeJob(String(v.get("jdText")),String(v.get("personaId")));this.overlay="";await this.load()}catch(error){this.fail("分析岗位",error)}}
 private async updateJobStatus(id:string,status:string){try{await this.jobActions().updateJobStatus(id,status);await this.load()}catch(error){this.fail("更新投递状态",error)}}
 private async deleteJob(id:string){try{await this.jobActions().deleteJob(id);await this.load()}catch(error){this.fail("删除岗位",error)}}
 private fail(label:string,error:unknown){this.tasks.upsert({id:crypto.randomUUID(),label,phase:"failed",message:(error as {message?:string}).message??"操作失败，请重试。",retryable:true})}
 private async pollTask(id:string,label:string){if(!this.source.getTask)return;try{if(Date.now()>=(this.taskDeadlines.get(id)??0)){await this.cancelTask(id);this.taskDeadlines.delete(id);return}const task=await this.source.getTask(id);const phase=String(task.state)as "started"|"progress"|"completed"|"failed"|"cancelled";const error=task.error as{message?:string}|undefined;this.tasks.upsert({id,label,phase,message:phase==="completed"?"处理完成。":phase==="failed"?(error?.message??"处理失败。"):phase==="cancelled"?"操作已取消。":"正在处理，你可以继续使用其他页面。",progress:typeof task.progress==="number"?task.progress:undefined,retryable:phase==="failed"});if(phase==="started"||phase==="progress")window.setTimeout(()=>void this.pollTask(id,label),200);else this.taskDeadlines.delete(id)}catch(error){this.taskDeadlines.delete(id);this.fail(label,error)}}
 private async cancelTask(id:string){if(!this.source.cancelTask)return;try{await this.source.cancelTask(id);const current=this.tasks.list().find(x=>x.id===id);this.tasks.upsert({id,label:current?.label??"后台任务",phase:"cancelled",message:"操作已取消。"})}catch(error){this.fail("取消任务",error)}}
 private async demoTask(action:string,label:string){const map:Record<string,"generate_resume"|"parse_job"|"generate_learning_path"|"test_provider">={"generate-resume":"generate_resume","analyze-job":"parse_job","generate-learning":"generate_learning_path","export-pdf":"generate_resume","test-provider":"test_provider","import-experience":"parse_job"};try{const id=await this.source.startTask(map[action]??"parse_job");if(!id)return;this.taskDeadlines.set(id,Date.now()+120_000);this.tasks.upsert({id,label,phase:"started",message:"任务已提交。",progress:0});void this.pollTask(id,label)}catch(error){this.fail(label,error)}}
}
