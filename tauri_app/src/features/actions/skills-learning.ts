import type { SkillLearningActions, WorkspaceDataSource } from "../../api/data-source";
import type { TaskStore } from "../../shared/state/tasks";
import { renderSkillDialog, renderWhatIfDialog } from "../pages";
type Source = WorkspaceDataSource & SkillLearningActions;
const report=(tasks:TaskStore,label:string,phase:"completed"|"failed",message:string)=>tasks.upsert({id:crypto.randomUUID(),label,phase,message,...(phase==="completed"?{progress:100}:{retryable:true})});
export function bind(root:HTMLElement,source:Source,tasks:TaskStore,reload:()=>Promise<void>){
 const close=()=>root.querySelector(".modal-backdrop:last-child")?.remove();
 const wire=()=>{
  root.querySelector<HTMLElement>("[data-close-overlay]")?.addEventListener("click",close);
  root.querySelector<HTMLFormElement>("[data-skill-form]")?.addEventListener("submit",async event=>{event.preventDefault();const form=event.currentTarget as HTMLFormElement;const v=new FormData(form);try{await source.saveCustomSkill({id:form.dataset.id||undefined,name:String(v.get("name")),category:String(v.get("category")),level:Number(v.get("level"))});close();await reload()}catch(error){report(tasks,"保存技能","failed",(error as Error).message)}});
  root.querySelector<HTMLFormElement>("[data-what-if-form]")?.addEventListener("submit",async event=>{event.preventDefault();const v=new FormData(event.currentTarget as HTMLFormElement);const list=(name:string)=>String(v.get(name)).split(/[,，]/).map(x=>x.trim()).filter(Boolean);try{const result=await source.simulateWhatIf(list("required"),list("current"),list("hypothetical"));report(tasks,"假设分析","completed",`预计匹配变化：${JSON.stringify(result)}`);close()}catch(error){report(tasks,"假设分析","failed",(error as Error).message)}});
 };
 const mount=(html:string)=>{root.insertAdjacentHTML("beforeend",html);wire()};
 root.querySelector<HTMLElement>('[data-action="add-skill"]')?.addEventListener("click",()=>mount(renderSkillDialog()));
 root.querySelector<HTMLElement>("[data-what-if]")?.addEventListener("click",()=>mount(renderWhatIfDialog()));
 root.querySelector<HTMLInputElement>("[data-skill-search]")?.addEventListener("change",async event=>{try{const values=await source.searchSkills((event.currentTarget as HTMLInputElement).value);report(tasks,"技能搜索","completed",`找到 ${values.length} 项技能。`)}catch(error){report(tasks,"技能搜索","failed",(error as Error).message)}});
 root.querySelectorAll<HTMLElement>("[data-edit-skill]").forEach(node=>node.addEventListener("click",async()=>{const skill=(await source.load()).skills.find(x=>x.id===node.dataset.editSkill);if(skill)mount(renderSkillDialog(skill))}));
 root.querySelectorAll<HTMLElement>("[data-delete-skill]").forEach(node=>node.addEventListener("click",async()=>{try{await source.deleteCustomSkill(node.dataset.deleteSkill??"");await reload()}catch(error){report(tasks,"删除技能","failed",(error as Error).message)}}));
 root.querySelectorAll<HTMLSelectElement>("[data-learning-status]").forEach(node=>node.addEventListener("change",async()=>{try{await source.updateLearning(node.dataset.learningStatus??"",node.value);await reload()}catch(error){report(tasks,"更新学习进度","failed",(error as Error).message)}}));
 root.querySelectorAll<HTMLElement>("[data-complete-learning]").forEach(node=>node.addEventListener("click",async()=>{try{await source.completeLearning(node.dataset.completeLearning??"");report(tasks,"转为经历","completed","学习成果已加入经历库。");await reload()}catch(error){report(tasks,"转为经历","failed",(error as Error).message)}}));
}
