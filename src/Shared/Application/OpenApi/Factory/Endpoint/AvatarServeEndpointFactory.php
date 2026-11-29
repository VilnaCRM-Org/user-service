<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Endpoint;

use ApiPlatform\OpenApi\Model;
use ApiPlatform\OpenApi\OpenApi;
use App\User\Domain\Contract\AvatarStorageInterface;
use ArrayObject;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

final class AvatarServeEndpointFactory implements EndpointFactoryInterface
{
    private const KEY_EXAMPLE = '0123456789abcdef0123456789abcdef.webp';
    private const SUMMARY = 'Serves a profile photo';

    private string $endpointUri = '/avatars/{key}';

    public function __construct(string $apiPrefix)
    {
        $this->endpointUri = $apiPrefix . $this->endpointUri;
    }

    #[\Override]
    public function createEndpoint(OpenApi $openApi): void
    {
        $openApi->getPaths()->addPath($this->endpointUri, $this->createPathItem());
    }

    private function createPathItem(): Model\PathItem
    {
        return new Model\PathItem(
            summary: self::SUMMARY,
            description: 'Public. Returns the stored 512x512 WebP image.',
            get: $this->createOperation(),
        );
    }

    private function createOperation(): Model\Operation
    {
        return new Model\Operation(
            operationId: 'avatar_serve_get',
            summary: self::SUMMARY,
            description: 'Serves the re-encoded image stored under a server-generated key.',
            tags: ['User'],
            parameters: [$this->createKeyParameter()],
            responses: [
                HttpResponse::HTTP_OK => $this->createImageResponse(),
                HttpResponse::HTTP_NOT_FOUND => $this->createNotFoundResponse(),
            ],
            security: [],
        );
    }

    private function createKeyParameter(): Model\Parameter
    {
        return new Model\Parameter(
            name: 'key',
            in: 'path',
            description: 'Server-generated avatar object key.',
            required: true,
            schema: [
                'type' => 'string',
                'pattern' => '^' . AvatarStorageInterface::KEY_PATTERN . '$',
            ],
            example: self::KEY_EXAMPLE,
        );
    }

    private function createImageResponse(): Model\Response
    {
        return new Model\Response(
            description: 'The avatar image.',
            content: new ArrayObject([
                'image/webp' => new Model\MediaType(
                    schema: new ArrayObject(['type' => 'string', 'format' => 'binary']),
                ),
            ]),
            headers: new ArrayObject([
                'Cache-Control' => [
                    'description' => 'Cache control policy.',
                    'schema' => ['type' => 'string'],
                    'example' => 'public, max-age=86400, immutable',
                ],
            ]),
        );
    }

    private function createNotFoundResponse(): Model\Response
    {
        return new Model\Response(
            description: 'No avatar is stored under this key.',
            content: new ArrayObject([
                'application/problem+json' => new Model\MediaType(
                    schema: new ArrayObject($this->createProblemSchema()),
                    example: [
                        'type' => '/errors/404',
                        'title' => 'An error occurred',
                        'detail' => 'Avatar not found.',
                        'status' => HttpResponse::HTTP_NOT_FOUND,
                    ],
                ),
            ]),
        );
    }

    /**
     * @return array<string, string|array<string, array<string, string>|string>>
     */
    private function createProblemSchema(): array
    {
        return [
            'type' => 'object',
            'properties' => [
                'type' => ['type' => 'string'],
                'title' => ['type' => 'string'],
                'detail' => ['type' => 'string'],
                'status' => ['type' => 'integer'],
            ],
            'required' => ['type', 'title', 'detail', 'status'],
        ];
    }
}
