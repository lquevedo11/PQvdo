// Portable MODEL of our deadline ownership/arbitration. Not WinHTTP validation.
#include <cassert>
#include <atomic>
#include <memory>
#include <mutex>
#include <thread>
#include <iostream>

struct Evidence {
    std::atomic<int> close_calls{0}, deadline_results{0}, normal_results{0}, notifications{0};
    std::atomic<bool> deleted{false}, callback_context_freed{false};
};
struct Model {
    std::mutex m;
    Evidence& e;
    unsigned depth = 0;
    bool pending=false, expired=false, drained=false, closing=false, waiter=false, async=true;
    explicit Model(Evidence& x) : e(x) {}
    bool enter() {
        std::lock_guard<std::mutex> lock(m);
        if(expired || pending || closing) return false;
        ++depth;
        return true;
    }
    void close_locked() {
        if(closing) return;
        if(depth) { pending=true; return; }
        closing=true;
        ++e.close_calls;
    }
    void leave() {
        std::lock_guard<std::mutex> lock(m);
        assert(depth);
        if(--depth==0 && pending) { pending=false; close_locked(); }
    }
    void expire() {
        std::lock_guard<std::mutex> lock(m);
        if(!async || expired || closing) return;
        expired=true; close_locked();
    }
    void terminal(bool late) {
        std::lock_guard<std::mutex> lock(m);
        if(!async || expired) return;
        if(late) { expired=true; close_locked(); }
        else { async=false; ++e.normal_results; close_locked(); }
    }
    void drain() {
        std::lock_guard<std::mutex> lock(m);
        assert(closing && depth==0);
        drained=true;
    }
    void register_provider_waiter() {
        std::lock_guard<std::mutex> lock(m);
        assert(closing);
        waiter=true;
    }
};
std::shared_ptr<Model> connection(Evidence& e) {
    return std::shared_ptr<Model>(new Model(e), [&e](Model* p) {
        bool publish, notify;
        {std::lock_guard<std::mutex> lock(p->m);
         publish=p->expired && p->drained && p->async;
         notify=p->waiter;}
        delete p; e.deleted=true;
        if(publish) {
            // Deletion and context release must precede publication.
            assert(e.callback_context_freed && e.deleted);
            ++e.deadline_results;
        }
        if(notify) { assert(e.deadline_results==1); ++e.notifications; }
    });
}
int main() {
    {
        Evidence e; auto c=connection(e);
        assert(c->enter()); // outer startup guard
        std::thread t([c]{c->expire();});
        t.join();
        assert(!c->enter()); // late send forbidden
        assert(e.close_calls==0);
        c->terminal(false); // must not publish normal
        c->leave(); assert(e.close_calls==1); c->drain();
        e.callback_context_freed=true; c.reset();
        assert(e.deadline_results==1 && e.normal_results==0);
    }
    {
        Evidence e; auto c=connection(e); auto callback=c; auto timer=c;
        assert(c->enter()); assert(c->enter()); // nested/reentrant callback
        std::thread t([&]{timer->expire();}); t.join();
        assert(!c->enter() && !e.close_calls);
        c->leave(); assert(!e.close_calls);
        c->leave(); assert(e.close_calls==1);
        callback->drain(); callback->register_provider_waiter();
        c.reset(); callback.reset();
        e.callback_context_freed=true;
        assert(!e.deadline_results && !e.notifications);
        timer.reset(); // no publish until timer and callback anchors are gone
        assert(e.deadline_results==1 && e.notifications==1 && e.deleted);
    }
    {
        Evidence e; auto c=connection(e); c->terminal(false); c->expire();
        assert(e.normal_results==1 && e.close_calls==1 && !c->expired);
        c->drain(); e.callback_context_freed=true; c.reset();
        assert(e.deadline_results==0);
    }
    {
        Evidence e; auto c=connection(e); assert(c->enter());
        c->terminal(true); c->expire(); // terminal sees expired wall clock
        assert(!e.normal_results && !e.close_calls);
        c->leave(); c->drain(); e.callback_context_freed=true; c.reset();
        assert(e.deadline_results==1 && e.close_calls==1);
    }
    for(int i=0;i<1000;++i) {
        Evidence e; auto c=connection(e);
        std::thread a([c]{c->expire();});
        std::thread b([c]{c->terminal(false);});
        a.join(); b.join();
        assert(e.close_calls==1);
        c->drain(); e.callback_context_freed=true; c.reset();
        assert(e.deadline_results+e.normal_results==1);
    }
    std::cout << "PASS portable model: 4 deterministic lifecycle cases + 1000 terminal races; exactly one close/result\n";
}
