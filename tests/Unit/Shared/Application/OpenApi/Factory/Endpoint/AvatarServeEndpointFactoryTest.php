<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model\Operation;
use ApiPlatform\OpenApi\Model\PathItem;
use ApiPlatform\OpenApi\Model\Paths;
use ApiPlatform\OpenApi\OpenApi;
use App\Shared\Application\OpenApi\Factory\Endpoint\AvatarServeEndpointFactory;
use App\Tests\Unit\UnitTestCase;

final class AvatarServeEndpointFactoryTest extends UnitTestCase
{
    public function testCreateEndpointDocumentsThePublicAvatarRoute(): void
    {
        [$path, $item] = $this->createAvatarPathItem();

        $this->assertSame('/api/avatars/{key}', $path);
        $operation = $item->getGet();
        $this->assertInstanceOf(Operation::class, $operation);
        $this->assertSame('avatar_serve_get', $operation->getOperationId());
        $this->assertSame([], $operation->getSecurity());
        $this->assertSame([200, 404, 503], array_keys($operation->getResponses()));
        $content = (array) $operation->getResponses()[200]->getContent();
        $this->assertArrayHasKey('image/webp', $content);
        $this->assertSame('key', $operation->getParameters()[0]->getName());
        $this->assertSame(
            '^[a-f0-9]{32}\.webp$',
            $operation->getParameters()[0]->getSchema()['pattern']
        );
    }

    public function testTheProblemResponsesCarryTheirStatusAndDetail(): void
    {
        [, $item] = $this->createAvatarPathItem();
        $responses = $item->getGet()?->getResponses() ?? [];

        $details = [
            404 => 'Avatar not found.',
            503 => 'Avatar storage is temporarily unavailable.',
        ];

        foreach ($details as $status => $detail) {
            $example = $responses[$status]->getContent()['application/problem+json']->getExample();
            $this->assertSame('/errors/' . $status, $example['type']);
            $this->assertSame('An error occurred', $example['title']);
            $this->assertSame($detail, $example['detail']);
            $this->assertSame($status, $example['status']);
        }
        $this->assertSame(
            'no-store',
            $responses[503]->getHeaders()['Cache-Control']['example']
        );
    }

    /**
     * @return array{string, PathItem}
     */
    private function createAvatarPathItem(): array
    {
        $paths = $this->createMock(Paths::class);
        $openApi = $this->createMock(OpenApi::class);
        $openApi->method('getPaths')->willReturn($paths);
        $captured = ['', new PathItem()];
        $paths->expects($this->once())
            ->method('addPath')
            ->willReturnCallback(
                static function (string $path, PathItem $item) use (&$captured): Paths {
                    $captured = [$path, $item];

                    return new Paths();
                }
            );

        (new AvatarServeEndpointFactory('/api'))->createEndpoint($openApi);

        return $captured;
    }
}
