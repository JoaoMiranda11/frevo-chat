package house

import "container/heap"

type Point struct {
	X int `json:"x"`
	Y int `json:"y"`
}

// FindPath calcula o menor caminho em um grid 2D usando A* (4 direções).
// Retorna a sequência de passos excluindo o ponto inicial.
func FindPath(width, height int, blocked map[Point]bool, start, goal Point) []Point {
	if start == goal {
		return nil
	}
	if goal.X < 0 || goal.X >= width || goal.Y < 0 || goal.Y >= height {
		return nil
	}
	if blocked[goal] {
		return nil
	}

	open := &nodeHeap{}
	heap.Init(open)
	heap.Push(open, &astarNode{p: start, g: 0, f: manhattan(start, goal)})

	cameFrom := map[Point]Point{}
	gScore := map[Point]int{start: 0}
	closed := map[Point]bool{}

	dirs := [4]Point{{1, 0}, {-1, 0}, {0, 1}, {0, -1}}

	for open.Len() > 0 {
		curr := heap.Pop(open).(*astarNode)
		if curr.p == goal {
			return reconstructPath(cameFrom, start, goal)
		}
		if closed[curr.p] {
			continue
		}
		closed[curr.p] = true

		for _, d := range dirs {
			next := Point{X: curr.p.X + d.X, Y: curr.p.Y + d.Y}
			if next.X < 0 || next.X >= width || next.Y < 0 || next.Y >= height {
				continue
			}
			if blocked[next] || closed[next] {
				continue
			}
			tentativeG := curr.g + 1
			if prev, ok := gScore[next]; !ok || tentativeG < prev {
				cameFrom[next] = curr.p
				gScore[next] = tentativeG
				heap.Push(open, &astarNode{
					p: next,
					g: tentativeG,
					f: tentativeG + manhattan(next, goal),
				})
			}
		}
	}
	return nil
}

func reconstructPath(cameFrom map[Point]Point, start, goal Point) []Point {
	var rev []Point
	for p := goal; p != start; p = cameFrom[p] {
		rev = append(rev, p)
	}
	for i, j := 0, len(rev)-1; i < j; i, j = i+1, j-1 {
		rev[i], rev[j] = rev[j], rev[i]
	}
	return rev
}

func manhattan(a, b Point) int {
	dx := a.X - b.X
	if dx < 0 {
		dx = -dx
	}
	dy := a.Y - b.Y
	if dy < 0 {
		dy = -dy
	}
	return dx + dy
}

type astarNode struct {
	p Point
	g int
	f int
}

type nodeHeap []*astarNode

func (h nodeHeap) Len() int           { return len(h) }
func (h nodeHeap) Less(i, j int) bool { return h[i].f < h[j].f }
func (h nodeHeap) Swap(i, j int)      { h[i], h[j] = h[j], h[i] }
func (h *nodeHeap) Push(x any)        { *h = append(*h, x.(*astarNode)) }
func (h *nodeHeap) Pop() any {
	old := *h
	n := len(old)
	item := old[n-1]
	*h = old[:n-1]
	return item
}
