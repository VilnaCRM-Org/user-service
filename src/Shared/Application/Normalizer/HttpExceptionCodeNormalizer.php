<?php

declare(strict_types=1);

namespace App\Shared\Application\Normalizer;

use App\Shared\Application\Resolver\HttpExceptionErrorCodeResolver;
use GraphQL\Error\Error;
use Symfony\Component\HttpKernel\Exception\HttpExceptionInterface;
use Symfony\Component\Serializer\Normalizer\NormalizerInterface;

/**
 * Decorates API Platform's GraphQL HTTP exception normalizer and adds
 * `extensions.code`, so `message` and `extensions.status` stay as they are.
 */
final readonly class HttpExceptionCodeNormalizer implements NormalizerInterface
{
    public function __construct(
        private NormalizerInterface $inner,
        private HttpExceptionErrorCodeResolver $codeResolver
    ) {
    }

    /**
     * @param Error $object
     * @param string|null $format
     * @param array<string,array<string>> $context
     *
     * @return array<string, array<string, int|string>|string>
     */
    #[\Override]
    public function normalize(
        mixed $object,
        mixed $format = null,
        array $context = []
    ): array {
        /** @var array<string, array<string, int|string>|string> $error */
        $error = $this->inner->normalize($object, $format, $context);
        /** @var HttpExceptionInterface $exception */
        $exception = $object->getPrevious();

        $error['extensions']['code'] = $this->codeResolver->resolve($exception);

        return $error;
    }

    /**
     * @param object $data
     * @param string|null $format
     * @param array<string> $context
     */
    #[\Override]
    public function supportsNormalization(
        mixed $data,
        mixed $format = null,
        array $context = []
    ): bool {
        return $this->inner->supportsNormalization($data, $format, $context);
    }

    /**
     * @return array<false>
     *
     * @psalm-return array{'GraphQL\\Error\\Error'::class: false}
     */
    #[\Override]
    public function getSupportedTypes(?string $format): array
    {
        return [Error::class => false];
    }
}
